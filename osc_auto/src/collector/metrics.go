package collector

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strings"
	"time"

	"github.com/shirou/gopsutil/v3/cpu"
	"github.com/shirou/gopsutil/v3/disk"
	"github.com/shirou/gopsutil/v3/mem"
	"github.com/shirou/gopsutil/v3/net"
	"github.com/shirou/gopsutil/v3/process"
	"omnisight/osc_auto/internal/config"
)

// Metrics contains host-wide, cumulative network counters and current resource use.
type Metrics struct {
	CPUPercent              float64         `json:"cpu_percent"`
	RAMUsedBytes            uint64          `json:"ram_used_bytes"`
	RAMTotalBytes           uint64          `json:"ram_total_bytes"`
	RAMPercent              float64         `json:"ram_percent"`
	DiskFreeBytes           uint64          `json:"disk_free_bytes"`
	DiskUsedPercent         float64         `json:"disk_used_percent"`
	NetworkRXBytes          uint64          `json:"network_rx_bytes"`
	NetworkTXBytes          uint64          `json:"network_tx_bytes"`
	DiskReadBytes           uint64          `json:"disk_read_bytes"`
	DiskWriteBytes          uint64          `json:"disk_write_bytes"`
	NetworkRXBytesPerSecond float64         `json:"network_rx_bytes_per_second"`
	NetworkTXBytesPerSecond float64         `json:"network_tx_bytes_per_second"`
	TopCPUProcesses         []ProcessMetric `json:"top_cpu_processes"`
	TopMemoryProcesses      []ProcessMetric `json:"top_memory_processes"`
}

type ProcessMetric struct {
	PID         int32   `json:"pid"`
	Name        string  `json:"name"`
	CPUPercent  float64 `json:"cpu_percent"`
	MemoryBytes uint64  `json:"memory_bytes"`
}

type processSample struct {
	cpuSeconds float64
	created    int64
}

// Collector keeps only the previous sample so rates are calculated without extra polling.
type Collector struct {
	previousAt time.Time
	previousRX uint64
	previousTX uint64
	processes  map[int32]processSample
}

type Payload struct {
	AgentID     string    `json:"agent_id"`
	CompanyID   string    `json:"company_id"`
	AreaID      string    `json:"area_id"`
	StoreID     string    `json:"store_id"`
	CompanyCode string    `json:"company_code"`
	AreaCode    string    `json:"area_code"`
	Timestamp   time.Time `json:"timestamp"`
	Metrics     Metrics   `json:"metrics"`
}

// Collect measures the host. diskPath selects the filesystem to report.
func Collect(ctx context.Context, diskPath string) (Metrics, error) {
	return new(Collector).Collect(ctx, diskPath)
}

func (c *Collector) Collect(ctx context.Context, diskPath string) (Metrics, error) {
	if diskPath == "" {
		if runtime.GOOS == "windows" {
			diskPath = filepath.VolumeName(os.Getenv("SystemRoot")) + `\`
			if diskPath == `\` {
				diskPath = `C:\`
			}
		} else {
			diskPath = "/"
		}
	}
	// A short sample interval yields a real CPU percentage on the first collection.
	percent, err := cpu.PercentWithContext(ctx, time.Second, false)
	if err != nil || len(percent) == 0 {
		return Metrics{}, fmt.Errorf("collect CPU: %w", nonNil(err))
	}
	ram, err := mem.VirtualMemoryWithContext(ctx)
	if err != nil {
		return Metrics{}, fmt.Errorf("collect RAM: %w", err)
	}
	storage, err := disk.UsageWithContext(ctx, diskPath)
	if err != nil {
		return Metrics{}, fmt.Errorf("collect disk: %w", err)
	}
	interfaces, err := net.IOCountersWithContext(ctx, true)
	if err != nil {
		return Metrics{}, fmt.Errorf("collect network: %w", err)
	}
	var rx, tx uint64
	for _, nic := range interfaces {
		// Loopback traffic does not represent host network traffic.
		if nic.Name == "lo" || strings.HasPrefix(strings.ToLower(nic.Name), "loopback") {
			continue
		}
		rx += nic.BytesRecv
		tx += nic.BytesSent
	}
	diskCounters, err := disk.IOCountersWithContext(ctx)
	if err != nil {
		return Metrics{}, fmt.Errorf("collect disk I/O: %w", err)
	}
	var readBytes, writeBytes uint64
	for _, drive := range diskCounters {
		readBytes += drive.ReadBytes
		writeBytes += drive.WriteBytes
	}
	metrics := Metrics{CPUPercent: percent[0], RAMUsedBytes: ram.Used, RAMTotalBytes: ram.Total,
		RAMPercent: ram.UsedPercent, DiskFreeBytes: storage.Free, DiskUsedPercent: storage.UsedPercent,
		NetworkRXBytes: rx, NetworkTXBytes: tx, DiskReadBytes: readBytes, DiskWriteBytes: writeBytes}
	now := time.Now()
	if elapsed := now.Sub(c.previousAt).Seconds(); !c.previousAt.IsZero() && elapsed > 0 {
		if rx >= c.previousRX {
			metrics.NetworkRXBytesPerSecond = float64(rx-c.previousRX) / elapsed
		}
		if tx >= c.previousTX {
			metrics.NetworkTXBytesPerSecond = float64(tx-c.previousTX) / elapsed
		}
	}
	c.collectProcesses(ctx, now, &metrics)
	c.previousAt, c.previousRX, c.previousTX = now, rx, tx
	return metrics, nil
}

func (c *Collector) collectProcesses(ctx context.Context, now time.Time, metrics *Metrics) {
	processes, err := process.ProcessesWithContext(ctx)
	if err != nil {
		return
	}
	previous := c.processes
	current := make(map[int32]processSample, len(processes))
	type candidate struct {
		metric  ProcessMetric
		process *process.Process
	}
	all := make([]candidate, 0, len(processes))
	for _, p := range processes {
		if ctx.Err() != nil {
			break
		}
		created, err := p.CreateTimeWithContext(ctx)
		if err != nil {
			continue
		}
		times, err := p.TimesWithContext(ctx)
		if err != nil {
			continue
		}
		cpuSeconds := times.User + times.System
		current[p.Pid] = processSample{cpuSeconds: cpuSeconds, created: created}
		var cpuPercent float64
		if old, ok := previous[p.Pid]; ok && old.created == created {
			elapsed := now.Sub(c.previousAt).Seconds()
			if elapsed > 0 && cpuSeconds >= old.cpuSeconds {
				cpuPercent = (cpuSeconds - old.cpuSeconds) / elapsed * 100
			}
		}
		memory, err := p.MemoryInfoWithContext(ctx)
		if err != nil || memory == nil {
			continue
		}
		all = append(all, candidate{metric: ProcessMetric{PID: p.Pid, CPUPercent: cpuPercent, MemoryBytes: memory.RSS}, process: p})
	}
	c.processes = current
	fill := func(byCPU bool) []ProcessMetric {
		sort.Slice(all, func(i, j int) bool {
			if byCPU && all[i].metric.CPUPercent != all[j].metric.CPUPercent {
				return all[i].metric.CPUPercent > all[j].metric.CPUPercent
			}
			if !byCPU && all[i].metric.MemoryBytes != all[j].metric.MemoryBytes {
				return all[i].metric.MemoryBytes > all[j].metric.MemoryBytes
			}
			return all[i].metric.PID < all[j].metric.PID
		})
		result := make([]ProcessMetric, 0, 5)
		for _, item := range all {
			if len(result) == 5 {
				break
			}
			name, err := item.process.NameWithContext(ctx)
			if err != nil {
				continue
			}
			item.metric.Name = name
			result = append(result, item.metric)
		}
		return result
	}
	metrics.TopCPUProcesses = fill(true)
	metrics.TopMemoryProcesses = fill(false)
}

func nonNil(err error) error {
	if err == nil {
		return errors.New("no CPU samples")
	}
	return err
}

// Signature returns lowercase hex HMAC-SHA256 over the exact transmitted body.
func Signature(body, secret []byte) string {
	mac := hmac.New(sha256.New, secret)
	_, _ = mac.Write(body)
	return hex.EncodeToString(mac.Sum(nil))
}

type Sender struct {
	Endpoint string
	AgentID  string
	Secret   []byte
	Client   *http.Client
	Tenant   *config.Poller
}

func (s Sender) Send(ctx context.Context, metrics Metrics) error {
	if s.AgentID == "" || len(s.Secret) == 0 {
		return errors.New("agent ID and secret are required")
	}
	if s.Tenant == nil {
		return errors.New("tenant context is required")
	}
	tenant, ok := s.Tenant.Current()
	if !ok || tenant.AgentID != s.AgentID {
		return errors.New("tenant context unavailable or stale")
	}
	u, err := url.Parse(s.Endpoint)
	if err != nil || u.Host == "" || !config.SecureAgentURL(u) || u.User != nil {
		return errors.New("telemetry endpoint must use HTTPS or Docker loopback without userinfo")
	}
	if u.RawQuery != "" || u.Fragment != "" {
		return errors.New("telemetry endpoint must not contain query or fragment")
	}
	body, err := json.Marshal(Payload{
		AgentID: s.AgentID, CompanyID: tenant.CompanyID, AreaID: tenant.AreaID,
		StoreID: tenant.StoreID, CompanyCode: tenant.CompanyCode, AreaCode: tenant.AreaCode,
		Timestamp: time.Now().UTC(), Metrics: metrics,
	})
	if err != nil {
		return fmt.Errorf("encode telemetry: %w", err)
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, s.Endpoint, strings.NewReader(string(body)))
	if err != nil {
		return fmt.Errorf("prepare telemetry: %w", err)
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Agent-Signature", Signature(body, s.Secret))
	client := s.Client
	if client == nil {
		client = &http.Client{}
	}
	boundedClient := *client
	if boundedClient.Timeout == 0 || boundedClient.Timeout > 10*time.Second {
		boundedClient.Timeout = 10 * time.Second
	}
	boundedClient.CheckRedirect = func(*http.Request, []*http.Request) error {
		return http.ErrUseLastResponse
	}
	resp, err := boundedClient.Do(req)
	if err != nil {
		return fmt.Errorf("send telemetry: %w", err)
	}
	defer resp.Body.Close()
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("telemetry rejected: HTTP %d", resp.StatusCode)
	}
	return nil
}

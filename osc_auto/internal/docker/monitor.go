package docker

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"

	"omnisight/osc_auto/internal/config"
	"omnisight/osc_auto/src/collector"
)

const socketPath = "/var/run/docker.sock"

type Monitor struct {
	AgentID       string
	Secret        []byte
	IncidentURL   string
	MetricsURL    string
	SocketPath    string
	DockerClient  *http.Client
	BackendClient *http.Client
	PollInterval  time.Duration
	CompanyID     string
}

type Incident struct {
	AgentID     string    `json:"agent_id"`
	ContainerID string    `json:"container_id"`
	Name        string    `json:"name,omitempty"`
	Action      string    `json:"action"`
	OOMKilled   bool      `json:"oom_killed"`
	ExitCode    int       `json:"exit_code,omitempty"`
	Timestamp   time.Time `json:"timestamp"`
}

type ContainerMetric struct {
	ContainerID      string  `json:"container_id"`
	Name             string  `json:"name,omitempty"`
	CPUPercent       float64 `json:"cpu_percent"`
	MemoryUsedBytes  uint64  `json:"memory_used_bytes"`
	MemoryLimitBytes uint64  `json:"memory_limit_bytes"`
}

type Metrics struct {
	AgentID    string            `json:"agent_id"`
	Timestamp  time.Time         `json:"timestamp"`
	Containers []ContainerMetric `json:"containers"`
}

type dockerEvent struct {
	Status   string `json:"status"`
	Action   string `json:"Action"`
	ID       string `json:"id"`
	TimeNano int64  `json:"timeNano"`
	Actor    struct {
		ID         string `json:"ID"`
		Attributes struct {
			Name     string `json:"name"`
			ExitCode string `json:"exitCode"`
		} `json:"Attributes"`
	} `json:"Actor"`
}

func (m *Monitor) Run(ctx context.Context, report func(error)) error {
	if m.AgentID == "" || len(m.Secret) == 0 || m.IncidentURL == "" || m.MetricsURL == "" {
		return errors.New("Docker monitor requires agent identity, secret, and incident/metrics URLs")
	}
	for _, endpoint := range []string{m.IncidentURL, m.MetricsURL} {
		if err := validateEndpoint(endpoint); err != nil {
			return err
		}
	}
	if report == nil {
		report = func(error) {}
	}
	if m.DockerClient == nil {
		path := m.SocketPath
		if path == "" {
			path = defaultSocketPath()
		}
		transport := &http.Transport{DialContext: func(ctx context.Context, _, _ string) (net.Conn, error) { return dialSocket(ctx, path) }, MaxIdleConnsPerHost: 2}
		m.DockerClient = &http.Client{Transport: transport, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	}
	if m.BackendClient == nil {
		m.BackendClient = &http.Client{}
	}
	interval := m.PollInterval
	if interval <= 0 {
		interval = 15 * time.Second
	}
	incidents := make(chan Incident, 64)
	go m.sendIncidents(ctx, incidents, report)
	go m.pollMetrics(ctx, interval, report)
	defer close(incidents)
	var since int64
	backoff := time.Second
	for ctx.Err() == nil {
		next, err := m.streamEvents(ctx, since, incidents)
		if next > since {
			since = next
		}
		if ctx.Err() != nil {
			break
		}
		if err != nil {
			report(fmt.Errorf("Docker event stream: %w", err))
		}
		select {
		case <-ctx.Done():
			return nil
		case <-time.After(backoff):
		}
		if backoff < 15*time.Second {
			backoff *= 2
		}
	}
	return nil
}

func validateEndpoint(raw string) error {
	u, err := url.Parse(raw)
	if err != nil || !config.SecureAgentURL(u) || u.Host == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" {
		return errors.New("Docker backend endpoint must be HTTPS or Docker loopback without userinfo, query, or fragment")
	}
	return nil
}

func (m *Monitor) dockerGet(ctx context.Context, path string) (*http.Response, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, "http://docker"+path, nil)
	if err != nil {
		return nil, err
	}
	resp, err := m.DockerClient.Do(req)
	if err != nil {
		return nil, err
	}
	if resp.StatusCode != http.StatusOK {
		resp.Body.Close()
		return nil, fmt.Errorf("Docker HTTP %d", resp.StatusCode)
	}
	return resp, nil
}

func (m *Monitor) scope(filters map[string][]string) {
	if m.CompanyID != "" {
		filters["label"] = []string{"omnisight.ct01.company=" + m.CompanyID}
	}
}

func (m *Monitor) streamEvents(ctx context.Context, since int64, out chan<- Incident) (int64, error) {
	filters := map[string][]string{"type": {"container"}, "event": {"die", "oom", "restart"}}
	m.scope(filters)
	encoded, _ := json.Marshal(filters)
	path := "/events?filters=" + url.QueryEscape(string(encoded))
	if since > 0 {
		path += "&since=" + strconv.FormatInt(since/1e9, 10)
	}
	resp, err := m.dockerGet(ctx, path)
	if err != nil {
		return since, err
	}
	defer resp.Body.Close()
	scanner := bufio.NewScanner(resp.Body)
	scanner.Buffer(make([]byte, 4096), 64<<10)
	for ctx.Err() == nil {
		if !scanner.Scan() {
			if err := scanner.Err(); err != nil {
				return since, err
			}
			return since, io.EOF
		}
		var event dockerEvent
		if err := json.Unmarshal(scanner.Bytes(), &event); err != nil {
			return since, err
		}
		if event.TimeNano <= since {
			continue
		}
		if event.TimeNano > since {
			since = event.TimeNano
		}
		action := event.Action
		if action == "" {
			action = event.Status
		}
		if action != "die" && action != "oom" && action != "restart" {
			continue
		}
		id := event.Actor.ID
		if id == "" {
			id = event.ID
		}
		if !validContainerID(id) {
			continue
		}
		name := event.Actor.Attributes.Name
		if len(name) > 255 {
			name = name[:255]
		}
		exitCode, _ := strconv.Atoi(event.Actor.Attributes.ExitCode)
		incident := Incident{AgentID: m.AgentID, ContainerID: id, Name: name, Action: action, OOMKilled: action == "oom", ExitCode: exitCode, Timestamp: time.Unix(0, event.TimeNano).UTC()}
		select {
		case out <- incident:
		case <-ctx.Done():
			return since, nil
		}
	}
	return since, nil
}

func (m *Monitor) sendIncidents(ctx context.Context, incidents <-chan Incident, report func(error)) {
	for incident := range incidents {
		requestCtx, cancel := context.WithTimeout(ctx, 900*time.Millisecond)
		err := m.send(requestCtx, m.IncidentURL, incident)
		cancel()
		if err != nil && ctx.Err() == nil {
			report(fmt.Errorf("send Docker incident: %w", err))
		}
	}
}

func (m *Monitor) send(ctx context.Context, endpoint string, payload any) error {
	body, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, bytes.NewReader(body))
	if err != nil {
		return err
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Agent-ID", m.AgentID)
	if m.CompanyID != "" {
		req.Header.Set("X-Agent-Company-ID", m.CompanyID)
	}
	req.Header.Set("X-Agent-Signature", collector.Signature(body, m.Secret))
	client := *m.BackendClient
	client.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	resp, err := client.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 1024))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("backend HTTP %d", resp.StatusCode)
	}
	return nil
}

func (m *Monitor) pollMetrics(ctx context.Context, interval time.Duration, report func(error)) {
	ticker := time.NewTicker(interval)
	defer ticker.Stop()
	for {
		requestCtx, cancel := context.WithTimeout(ctx, 10*time.Second)
		metrics, err := m.collectMetrics(requestCtx)
		if err == nil {
			err = m.send(requestCtx, m.MetricsURL, metrics)
		}
		cancel()
		if err != nil && ctx.Err() == nil {
			report(fmt.Errorf("Docker metrics: %w", err))
		}
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
		}
	}
}

func (m *Monitor) collectMetrics(ctx context.Context) (Metrics, error) {
	path := "/containers/json?all=0"
	if m.CompanyID != "" {
		filters := make(map[string][]string)
		m.scope(filters)
		encoded, _ := json.Marshal(filters)
		path += "&filters=" + url.QueryEscape(string(encoded))
	}
	resp, err := m.dockerGet(ctx, path)
	if err != nil {
		return Metrics{}, err
	}
	var containers []struct {
		ID    string   `json:"Id"`
		Names []string `json:"Names"`
	}
	err = json.NewDecoder(io.LimitReader(resp.Body, 2<<20)).Decode(&containers)
	resp.Body.Close()
	if err != nil {
		return Metrics{}, err
	}
	result := Metrics{AgentID: m.AgentID, Timestamp: time.Now().UTC(), Containers: make([]ContainerMetric, 0, len(containers))}
	for _, container := range containers {
		if !validContainerID(container.ID) {
			continue
		}
		resp, err := m.dockerGet(ctx, "/containers/"+url.PathEscape(container.ID)+"/stats?stream=false")
		if err != nil {
			return Metrics{}, err
		}
		var stats struct {
			CPUStats struct {
				CPUUsage struct {
					TotalUsage uint64 `json:"total_usage"`
				} `json:"cpu_usage"`
				SystemCPUUsage uint64 `json:"system_cpu_usage"`
				OnlineCPUs     uint64 `json:"online_cpus"`
			} `json:"cpu_stats"`
			PreCPUStats struct {
				CPUUsage struct {
					TotalUsage uint64 `json:"total_usage"`
				} `json:"cpu_usage"`
				SystemCPUUsage uint64 `json:"system_cpu_usage"`
			} `json:"precpu_stats"`
			MemoryStats struct {
				Usage uint64 `json:"usage"`
				Limit uint64 `json:"limit"`
				Stats struct {
					InactiveFile uint64 `json:"inactive_file"`
				} `json:"stats"`
			} `json:"memory_stats"`
		}
		err = json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&stats)
		resp.Body.Close()
		if err != nil {
			return Metrics{}, err
		}
		cpuDelta := uint64(0)
		systemDelta := uint64(0)
		if stats.CPUStats.CPUUsage.TotalUsage > stats.PreCPUStats.CPUUsage.TotalUsage {
			cpuDelta = stats.CPUStats.CPUUsage.TotalUsage - stats.PreCPUStats.CPUUsage.TotalUsage
		}
		if stats.CPUStats.SystemCPUUsage > stats.PreCPUStats.SystemCPUUsage {
			systemDelta = stats.CPUStats.SystemCPUUsage - stats.PreCPUStats.SystemCPUUsage
		}
		cpu := 0.0
		if systemDelta > 0 && stats.CPUStats.OnlineCPUs > 0 {
			cpu = float64(cpuDelta) / float64(systemDelta) * float64(stats.CPUStats.OnlineCPUs) * 100
		}
		memory := stats.MemoryStats.Usage
		if inactive := stats.MemoryStats.Stats.InactiveFile; inactive < memory {
			memory -= inactive
		}
		name := ""
		if len(container.Names) > 0 {
			name = strings.TrimPrefix(container.Names[0], "/")
			if len(name) > 255 {
				name = name[:255]
			}
		}
		result.Containers = append(result.Containers, ContainerMetric{container.ID, name, cpu, memory, stats.MemoryStats.Limit})
	}
	return result, nil
}

func validContainerID(id string) bool {
	if len(id) == 0 || len(id) > 64 {
		return false
	}
	for _, char := range id {
		if (char < '0' || char > '9') && (char < 'a' || char > 'f') {
			return false
		}
	}
	return true
}

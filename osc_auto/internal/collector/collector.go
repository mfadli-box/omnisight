package collector

import (
	"context"
	"fmt"
	"net"
	"os"
	"runtime"
	"time"

	"github.com/shirou/gopsutil/v3/cpu"
	"github.com/shirou/gopsutil/v3/disk"
	"github.com/shirou/gopsutil/v3/mem"
	netio "github.com/shirou/gopsutil/v3/net"
	"github.com/shirou/gopsutil/v3/process"
)

type Metrics struct {
	AgentID     string        `json:"agent_id"`
	Hostname    string        `json:"hostname"`
	OS          string        `json:"os"`
	CollectedAt time.Time     `json:"collected_at"`
	CPUPercent  float64       `json:"cpu_percent"`
	MemoryTotal uint64        `json:"memory_total_bytes"`
	MemoryFree  uint64        `json:"memory_free_bytes"`
	Partitions  []Partition   `json:"partitions"`
	MemoryUsed  uint64        `json:"memory_used_bytes"`
	DiskTotal   uint64        `json:"disk_total_bytes"`
	DiskUsed    uint64        `json:"disk_used_bytes"`
	Interfaces  []Interface   `json:"interfaces"`
	Processes   ProcessStatus `json:"processes"`
}

type Interface struct {
	Name          string `json:"name"`
	Up            bool   `json:"up"`
	Loopback      bool   `json:"loopback"`
	BytesSent     uint64 `json:"bytes_sent"`
	BytesReceived uint64 `json:"bytes_received"`
}

type ProcessStatus struct {
	Total        int `json:"total"`
	Running      int `json:"running"`
	Sleeping     int `json:"sleeping"`
	Stopped      int `json:"stopped"`
	Other        int `json:"other"`
	Inaccessible int `json:"inaccessible"`
}

func Collect(ctx context.Context, agentID, diskPath string) (Metrics, error) {
	host, err := os.Hostname()
	if err != nil {
		return Metrics{}, fmt.Errorf("hostname: %w", err)
	}
	cpuValues, err := cpu.PercentWithContext(ctx, time.Second, false)
	if err != nil || len(cpuValues) == 0 {
		return Metrics{}, fmt.Errorf("cpu collection failed")
	}
	memory, err := mem.VirtualMemoryWithContext(ctx)
	if err != nil {
		return Metrics{}, fmt.Errorf("memory: %w", err)
	}
	storage, err := disk.UsageWithContext(ctx, diskPath)
	if err != nil {
		return Metrics{}, fmt.Errorf("disk: %w", err)
	}
	interfaces, err := net.Interfaces()
	if err != nil {
		return Metrics{}, fmt.Errorf("interfaces: %w", err)
	}
	counters, err := netio.IOCountersWithContext(ctx, true)
	if err != nil {
		return Metrics{}, fmt.Errorf("network counters: %w", err)
	}
	counterByName := make(map[string]netio.IOCountersStat, len(counters))
	for _, counter := range counters {
		counterByName[counter.Name] = counter
	}
	items := make([]Interface, 0, len(interfaces))
	for _, item := range interfaces {
		items = append(items, Interface{Name: item.Name, Up: item.Flags&net.FlagUp != 0, Loopback: item.Flags&net.FlagLoopback != 0, BytesSent: counterByName[item.Name].BytesSent, BytesReceived: counterByName[item.Name].BytesRecv})
	}
	partitions, err := collectPartitions(ctx, diskPath, storage)
	if err != nil {
		return Metrics{}, err
	}
	pids, err := process.PidsWithContext(ctx)
	if err != nil {
		return Metrics{}, fmt.Errorf("processes: %w", err)
	}
	status := ProcessStatus{Total: len(pids)}
	for _, pid := range pids {
		if err := ctx.Err(); err != nil {
			return Metrics{}, err
		}
		p, err := process.NewProcessWithContext(ctx, pid)
		if err != nil {
			status.Inaccessible++
			continue
		}
		states, err := p.StatusWithContext(ctx)
		if err != nil || len(states) == 0 {
			status.Inaccessible++
			continue
		}
		switch states[0] {
		case "R", "running":
			status.Running++
		case "S", "D", "I", "sleep", "sleeping", "idle":
			status.Sleeping++
		case "T", "t", "stop", "stopped":
			status.Stopped++
		default:
			status.Other++
		}
	}
	return Metrics{AgentID: agentID, Hostname: host, OS: runtime.GOOS, CollectedAt: time.Now().UTC(), CPUPercent: cpuValues[0], MemoryTotal: memory.Total, MemoryUsed: memory.Used, MemoryFree: memory.Free, Partitions: partitions, DiskTotal: storage.Total, DiskUsed: storage.Used, Interfaces: items, Processes: status}, nil
}

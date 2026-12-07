package collector

import (
	"context"
	"fmt"

	"github.com/shirou/gopsutil/v3/disk"
)

type SystemMetricsPayload = Metrics

type Partition struct {
	Path        string  `json:"path"`
	Total       uint64  `json:"total_bytes"`
	Used        uint64  `json:"used_bytes"`
	Free        uint64  `json:"free_bytes"`
	UsedPercent float64 `json:"used_percent"`
}

func collectPartitions(ctx context.Context, defaultPath string, defaultUsage *disk.UsageStat) ([]Partition, error) {
	partitions, err := disk.PartitionsWithContext(ctx, false)
	if err != nil {
		return nil, fmt.Errorf("disk partitions: %w", err)
	}
	results := make([]Partition, 0, len(partitions)+1)
	seen := make(map[string]bool)
	add := func(path string, usage *disk.UsageStat) {
		results = append(results, Partition{Path: path, Total: usage.Total, Used: usage.Used, Free: usage.Free, UsedPercent: usage.UsedPercent})
		seen[path] = true
	}
	add(defaultPath, defaultUsage)
	for _, partition := range partitions {
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		if seen[partition.Mountpoint] {
			continue
		}
		usage, err := disk.UsageWithContext(ctx, partition.Mountpoint)
		if err != nil {
			continue
		}
		add(partition.Mountpoint, usage)
	}
	return results, nil
}

// CollectSystemMetrics collects a local snapshot without an agent identifier.
func CollectSystemMetrics() (SystemMetricsPayload, error) {
	path := defaultDiskPath()
	return Collect(context.Background(), "", path)
}

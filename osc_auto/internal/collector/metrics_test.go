package collector

import (
	"encoding/json"
	"testing"
)

func TestCollectSystemMetrics(t *testing.T) {
	metrics, err := CollectSystemMetrics()
	if err != nil {
		t.Fatalf("collect metrics: %v", err)
	}
	if metrics.MemoryTotal == 0 || metrics.MemoryUsed > metrics.MemoryTotal || metrics.MemoryFree > metrics.MemoryTotal {
		t.Fatalf("invalid memory metrics: %+v", metrics)
	}
	if metrics.CPUPercent < 0 || metrics.CPUPercent > 100 {
		t.Fatalf("invalid cpu percentage: %v", metrics.CPUPercent)
	}
	if len(metrics.Partitions) == 0 || metrics.Partitions[0].Total == 0 || metrics.Partitions[0].UsedPercent < 0 || metrics.Partitions[0].UsedPercent > 100 {
		t.Fatalf("invalid partition metrics: %+v", metrics.Partitions)
	}
	if len(metrics.Interfaces) == 0 {
		t.Fatal("no network interfaces")
	}
	data, err := json.Marshal(metrics)
	if err != nil {
		t.Fatalf("encode metrics: %v", err)
	}
	var decoded map[string]any
	if err := json.Unmarshal(data, &decoded); err != nil {
		t.Fatalf("decode metrics: %v", err)
	}
	if _, ok := decoded["memory_free_bytes"]; !ok {
		t.Fatal("missing memory_free_bytes")
	}
	interfaces := decoded["interfaces"].([]any)
	if _, ok := interfaces[0].(map[string]any)["bytes_received"]; !ok {
		t.Fatal("missing network counters")
	}
}

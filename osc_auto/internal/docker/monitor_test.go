package docker

import (
	"context"
	"crypto/hmac"
	"encoding/json"
	"io"
	"net/http"
	"runtime"
	"strings"
	"testing"
	"time"

	"omnisight/osc_auto/src/collector"
)

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(req *http.Request) (*http.Response, error) { return f(req) }
func response(body string) *http.Response {
	return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(body)), Header: make(http.Header)}
}

func TestIncidentStreamDelivery(t *testing.T) {
	reader, writer := io.Pipe()
	defer writer.Close()
	backend := make(chan Incident, 2)
	m := &Monitor{AgentID: "agent-1", Secret: []byte("test-secret"), IncidentURL: "https://backend.example/incidents", MetricsURL: "https://backend.example/metrics", PollInterval: time.Hour}
	m.DockerClient = &http.Client{Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
		switch req.URL.Path {
		case "/events":
			return &http.Response{StatusCode: 200, Body: reader, Header: make(http.Header)}, nil
		case "/containers/json":
			return response("[]"), nil
		default:
			t.Errorf("unexpected Docker route %s", req.URL.Path)
			return response("{}"), nil
		}
	})}
	m.BackendClient = &http.Client{Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
		body, err := io.ReadAll(req.Body)
		if err != nil {
			t.Error(err)
		}
		if !hmac.Equal([]byte(req.Header.Get("X-Agent-Signature")), []byte(collector.Signature(body, m.Secret))) {
			t.Error("invalid HMAC")
		}
		if req.URL.Path == "/incidents" {
			var incident Incident
			if err := json.Unmarshal(body, &incident); err != nil {
				t.Error(err)
			}
			backend <- incident
		}
		return response("{}"), nil
	})}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan error, 1)
	go func() { done <- m.Run(ctx, func(err error) { t.Error(err) }) }()
	start := time.Now()
	_, err := io.WriteString(writer, `{"Action":"oom","Actor":{"ID":"abcdef","Attributes":{"name":"app"}},"timeNano":1700000000000000000}`+"\n")
	if err != nil {
		t.Fatal(err)
	}
	select {
	case incident := <-backend:
		if incident.Action != "oom" || !incident.OOMKilled || incident.ContainerID != "abcdef" {
			t.Fatalf("unexpected incident: %+v", incident)
		}
		if elapsed := time.Since(start); elapsed >= time.Second {
			t.Fatalf("incident delivery took %v", elapsed)
		}
	case <-time.After(time.Second):
		t.Fatal("incident was not sent within one second")
	}
	cancel()
	writer.Close()
	select {
	case err := <-done:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(time.Second):
		t.Fatal("monitor did not stop")
	}
}

func TestMetricsBoundedHeap(t *testing.T) {
	m := &Monitor{AgentID: "agent-1"}
	m.DockerClient = &http.Client{Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
		if req.URL.Path == "/containers/json" {
			return response(`[{"Id":"abcdef","Names":["/app"]}]`), nil
		}
		return response(`{"cpu_stats":{"cpu_usage":{"total_usage":200},"system_cpu_usage":2000,"online_cpus":2},"precpu_stats":{"cpu_usage":{"total_usage":100},"system_cpu_usage":1000},"memory_stats":{"usage":1024,"limit":4096,"stats":{"inactive_file":256}}}`), nil
	})}
	runtime.GC()
	var before, after runtime.MemStats
	runtime.ReadMemStats(&before)
	metrics, err := m.collectMetrics(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	runtime.ReadMemStats(&after)
	if len(metrics.Containers) != 1 || metrics.Containers[0].CPUPercent != 20 || metrics.Containers[0].MemoryUsedBytes != 768 {
		t.Fatalf("unexpected metrics: %+v", metrics)
	}
	if delta := after.Alloc - before.Alloc; delta >= 15<<20 {
		t.Fatalf("poller heap increase %d bytes", delta)
	}
}

func TestRejectNonHTTPSBackend(t *testing.T) {
	m := &Monitor{AgentID: "agent", Secret: []byte("secret"), IncidentURL: "http://localhost/incidents", MetricsURL: "https://backend.example/metrics"}
	if err := m.Run(context.Background(), nil); err == nil {
		t.Fatal("insecure backend URL accepted")
	}
}

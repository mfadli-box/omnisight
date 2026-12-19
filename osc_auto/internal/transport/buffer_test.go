package transport

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync/atomic"
	"testing"
	"time"

	"omnisight/osc_auto/internal/collector"
)

func TestBufferRestartAndReplay(t *testing.T) {
	dir := t.TempDir()
	var online atomic.Bool
	received := make(chan report, 5)
	handler := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var sample report
		if err := json.NewDecoder(r.Body).Decode(&sample); err != nil {
			t.Error(err)
		}
		received <- sample
		if !online.Load() {
			w.WriteHeader(http.StatusServiceUnavailable)
			return
		}
		w.WriteHeader(http.StatusNoContent)
	})
	first, second := httptest.NewTLSServer(handler), httptest.NewTLSServer(handler)
	defer first.Close()
	defer second.Close()
	open := func() *Client {
		c, err := NewWithBackup(first.URL, second.URL, "agent-test", bytes.Repeat([]byte{1}, 32))
		if err != nil {
			t.Fatal(err)
		}
		c.HTTP.Transport = first.Client().Transport
		c.RuntimeMode = "windows_service"
		c.Deployment = "upgrade:4c5fde91-fba1-4a1b-b665-854f412790d3:A3.2"
		if err = c.EnableBuffer(dir); err != nil {
			t.Fatal(err)
		}
		return c
	}
	c := open()
	if c.SendTelemetry(context.Background(), collector.Metrics{Hostname: "private-host"}) == nil {
		t.Fatal("expected both endpoints to fail")
	}
	a, b := <-received, <-received
	if a.SampleID == "" || a.SampleID != b.SampleID {
		t.Fatal("sample id changed on failover")
	}
	path := filepath.Join(dir, bufferName)
	data, err := os.ReadFile(path)
	var records [][]byte
	if err != nil || json.Unmarshal(data, &records) != nil || len(records) != 1 || bytes.Contains(records[0], []byte("private-host")) {
		t.Fatal("missing or unencrypted buffer")
	}
	c = open()
	online.Store(true)
	if err := c.SendTelemetry(context.Background(), collector.Metrics{Hostname: "current"}); err != nil {
		t.Fatal(err)
	}
	if len(received) != 2 {
		t.Fatal("expected live sample and replay")
	}
	live, old := <-received, <-received
	if live.AgentInfo == nil || live.AgentInfo.Primary != first.URL || live.AgentInfo.Secondary != second.URL || live.AgentInfo.Version != "A3.6" || live.AgentInfo.Deployment != c.Deployment || old.AgentInfo != nil {
		t.Fatal("wrong agent inventory or metadata leaked into replay")
	}
	if live.Buffered || !old.Buffered || old.SampleID != a.SampleID || old.Hostname != "private-host" ||
		!old.CollectedAt.Equal(a.CollectedAt) {
		t.Fatal("invalid replay")
	}
	if len(open().pending.items) != 0 {
		t.Fatal("acknowledged sample restored")
	}
	if _, err := os.Stat(path); !os.IsNotExist(err) {
		t.Fatal("empty snapshot left behind")
	}
}

func TestBufferRejectsExpiredCorruptAndRotatedRecords(t *testing.T) {
	dir := t.TempDir()
	key := bytes.Repeat([]byte{1}, 32)
	open := func(id string) *Client {
		c := &Client{AgentID: id, Key: key}
		if err := c.EnableBuffer(dir); err != nil {
			t.Fatal(err)
		}
		return c
	}
	c := open("qa")
	push := func(at time.Time) {
		raw, err := json.Marshal(report{SystemMetricsPayload: collector.Metrics{AgentID: "qa", CollectedAt: at}, SampleID: "test"})
		if err != nil {
			t.Fatal(err)
		}
		if err := c.pending.push(raw); err != nil {
			t.Fatal(err)
		}
	}
	push(time.Now().Add(-25 * time.Hour))
	push(time.Now())
	push(time.Now())
	c.pending.items[1].data[0] ^= 1
	c.pending.mark(0)
	if err := c.pending.save(); err != nil {
		t.Fatal(err)
	}
	c = open("qa")
	if len(c.pending.items) != 1 {
		t.Fatal("invalid record retained or healthy record lost")
	}
	if len(open("another").pending.items) != 0 {
		t.Fatal("cross-agent replay")
	}
	push(time.Now())
	key = bytes.Repeat([]byte{2}, 32)
	if len(open("qa").pending.items) != 0 {
		t.Fatal("old credential accepted")
	}
}

func TestDayOfSamplesAndBoundedDrain(t *testing.T) {
	dir := t.TempDir()
	key := bytes.Repeat([]byte{2}, 32)
	open := func() *Client {
		c, err := New("https://example.org", "qa", key)
		if err != nil {
			t.Fatal(err)
		}
		if err = c.EnableBuffer(dir); err != nil {
			t.Fatal(err)
		}
		return c
	}
	c := open()
	// Prepopulate one day at 10s intervals without waiting a day.
	start := time.Now().UTC().Add(-24*time.Hour + 10*time.Second)
	for i := 0; i < 8640; i++ {
		at := start.Add(time.Duration(i) * 10 * time.Second)
		raw, err := json.Marshal(report{SystemMetricsPayload: collector.Metrics{CollectedAt: at, AgentID: "qa", Hostname: "private-host"}, SampleID: fmt.Sprint(i)})
		if err != nil {
			t.Fatal(err)
		}
		c.pending.appendItem(entry{c.pending.Seal(nil, nil, raw, nil), at.Add(maxAge), i / pageSamples})
	}
	if err := c.pending.save(); err != nil {
		t.Fatal(err)
	}
	c = open()
	if len(c.pending.items) != 8640 {
		t.Fatal(len(c.pending.items))
	}
	received := make(chan report, 30)
	srv := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, req *http.Request) {
		var r report
		if err := json.NewDecoder(req.Body).Decode(&r); err != nil {
			t.Error(err)
		}
		received <- r
		w.WriteHeader(204)
	}))
	defer srv.Close()
	c.Endpoint, _ = parseEndpoint(srv.URL)
	c.HTTP = srv.Client()
	if err := c.SendTelemetry(context.Background(), collector.Metrics{}); err != nil {
		t.Fatal(err)
	}
	if len(received) != 17 {
		t.Fatal("expected live then 16 samples", len(received))
	}
	if live := <-received; live.QueueDepth == nil || *live.QueueDepth != 8640 || live.Buffered {
		t.Fatal("wrong depth")
	}
	for i := 0; i < 16; i++ {
		r := <-received
		if !r.Buffered || r.SampleID != fmt.Sprint(i) || r.QueueDepth != nil {
			t.Fatal("invalid replay")
		}
	}
	if n := len(open().pending.items); n != 8640-16 {
		t.Fatal("checkpoint", n)
	}
}

func TestDiskBudgetAndPageRollover(t *testing.T) {
	dir := t.TempDir()
	c := Client{AgentID: "qa", Key: bytes.Repeat([]byte{1}, 32)}
	if err := c.EnableBuffer(dir); err != nil {
		t.Fatal(err)
	}
	body := bytes.Repeat([]byte("x"), maxBody)
	for i := 0; i < 205; i++ {
		if err := c.pending.push(body); err != nil {
			t.Fatal(err)
		}
	}
	if c.pending.items[0].part == 0 || c.pending.used > maxBytes {
		t.Fatal("did not evict oldest")
	}
	files, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	var total int64
	for _, f := range files {
		info, err := f.Info()
		if err != nil || info.Size() > pageBytes {
			t.Fatal("page too large")
		}
		total += info.Size()
	}
	if total > maxBytes || total < maxBytes-maxBody*2 {
		t.Fatal(total)
	}
}

func TestReportUninstall(t *testing.T) {
	marker := "install:4c5fde91-fba1-4a1b-b665-854f412790d3"
	var count atomic.Int32
	handler := func(code int) http.HandlerFunc {
		return func(w http.ResponseWriter, r *http.Request) {
			var event map[string]string
			if json.NewDecoder(r.Body).Decode(&event) != nil || len(event) != 3 || event["deployment"] != marker || event["agent_id"] != "qa" || event["event"] != "uninstall" || r.Header.Get("X-Signature") == "" {
				t.Error("unexpected uninstall payload")
			}
			count.Add(1)
			w.WriteHeader(code)
		}
	}
	primary, backup := httptest.NewTLSServer(handler(503)), httptest.NewTLSServer(handler(200))
	defer primary.Close()
	defer backup.Close()
	c, err := NewWithBackup(primary.URL, backup.URL, "qa", bytes.Repeat([]byte{1}, 32))
	if err != nil {
		t.Fatal(err)
	}
	c.HTTP = primary.Client()
	if c.ReportUninstall(context.Background(), "") == nil {
		t.Fatal("accepted empty marker")
	}
	if err = c.ReportUninstall(context.Background(), marker); err != nil || count.Load() != 2 || len(c.pending.items) > 0 {
		t.Fatal("uninstall failover", err)
	}
}

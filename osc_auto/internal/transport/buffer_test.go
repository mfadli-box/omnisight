package transport

import (
	"bytes"
	"context"
	"encoding/json"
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
	push(time.Now().Add(-6 * time.Minute))
	push(time.Now())
	push(time.Now())
	c.pending.items[1].data[0] ^= 1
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

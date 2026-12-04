package worklog

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestScanRegisterRetryAndChangedFile(t *testing.T) {
	dir := t.TempDir()
	name := "20261203-001.md"
	path := filepath.Join(dir, name)
	if err := os.WriteFile(path, []byte("first"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "ignored.md"), []byte("ignored"), 0600); err != nil {
		t.Fatal(err)
	}
	calls := 0
	server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls++
		if r.URL.Path != "/api/v1/agent/work-log" || r.Header.Get("Authorization") != "Bearer test-token" || r.Header.Get("X-Agent-ID") != "agent" {
			t.Errorf("invalid request headers or route")
		}
		var report Report
		if err := json.NewDecoder(r.Body).Decode(&report); err != nil {
			t.Error(err)
		}
		wantContent := "first"
		if calls >= 3 {
			wantContent = "second"
		}
		checksum := sha256.Sum256([]byte(wantContent))
		if report.DocPath != "osc_note/"+name || report.Filename != name || report.SizeBytes != len(wantContent) || report.ChecksumSHA256 != hex.EncodeToString(checksum[:]) {
			t.Errorf("invalid report: %+v", report)
		}
		if calls == 1 {
			w.WriteHeader(http.StatusServiceUnavailable)
		} else {
			w.WriteHeader(http.StatusAccepted)
		}
	}))
	defer server.Close()
	c := &Collector{Directory: dir, Endpoint: server.URL + "/api/v1/agent/work-log", AgentID: "agent", Token: "test-token", Client: server.Client()}
	if err := c.Scan(context.Background()); err == nil {
		t.Fatal("failed registration must be retried")
	}
	if err := c.Scan(context.Background()); err != nil {
		t.Fatal(err)
	}
	if err := c.Scan(context.Background()); err != nil || calls != 2 {
		t.Fatalf("unchanged report resent: calls=%d err=%v", calls, err)
	}
	if err := os.WriteFile(path, []byte("second"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := c.Scan(context.Background()); err != nil || calls != 3 {
		t.Fatalf("changed report not sent: calls=%d err=%v", calls, err)
	}
}

func TestScanIgnoresSymlinkAndOversizedFile(t *testing.T) {
	dir := t.TempDir()
	outside := filepath.Join(t.TempDir(), "secret")
	if err := os.WriteFile(outside, []byte("private"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(outside, filepath.Join(dir, "20261203-001.md")); err != nil {
		t.Skipf("symlink unavailable: %v", err)
	}
	if err := os.WriteFile(filepath.Join(dir, "20261203-002.md"), []byte(strings.Repeat("x", maxNoteSize+1)), 0600); err != nil {
		t.Fatal(err)
	}
	server := httptest.NewTLSServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		t.Error("unexpected registration")
	}))
	defer server.Close()
	c := &Collector{Directory: dir, Endpoint: server.URL + "/api/v1/agent/work-log", AgentID: "agent", Token: "test-token", Client: server.Client()}
	if err := c.Scan(context.Background()); err != nil {
		t.Fatal(err)
	}
}

func TestScanRejectsInsecureEndpoint(t *testing.T) {
	c := &Collector{Directory: t.TempDir(), Endpoint: "http://localhost/api/v1/agent/work-log", AgentID: "agent", Token: "token"}
	if err := c.Scan(context.Background()); err == nil {
		t.Fatal("HTTP endpoint accepted")
	}
}

func TestRunDetectsNewReportWithinTenSeconds(t *testing.T) {
	dir := t.TempDir()
	received := make(chan struct{}, 1)
	server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		received <- struct{}{}
		w.WriteHeader(http.StatusAccepted)
	}))
	defer server.Close()
	c := &Collector{Directory: dir, Endpoint: server.URL + "/api/v1/agent/work-log", AgentID: "agent", Token: "test-token", Client: server.Client()}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan struct{})
	go func() { c.Run(ctx, func(err error) { t.Error(err) }); close(done) }()
	if err := os.WriteFile(filepath.Join(dir, "20261203-003.md"), []byte("report"), 0600); err != nil {
		t.Fatal(err)
	}
	select {
	case <-received:
	case <-time.After(9 * time.Second):
		t.Fatal("new report not registered within ten seconds")
	}
	cancel()
	<-done
}

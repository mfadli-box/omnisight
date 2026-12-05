package fim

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

func TestWatcherReportsNewChecksumWithin500ms(t *testing.T) {
	target := filepath.Join(t.TempDir(), "passwd")
	if err := os.WriteFile(target, []byte("before"), 0600); err != nil {
		t.Fatal(err)
	}
	received := make(chan auditRecord, 8)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/v1/se/siem/ingest" || r.Method != http.MethodPost || r.Header.Get("Authorization") != "Bearer test-token" {
			w.WriteHeader(http.StatusUnauthorized)
			return
		}
		var event siemEvent
		if err := json.NewDecoder(r.Body).Decode(&event); err != nil || event.Agent.ID != "agent-test" || event.Rule.ID != "fim.file_modified" {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		var record auditRecord
		if err := json.Unmarshal([]byte(event.FullLog), &record); err != nil {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		received <- record
		w.WriteHeader(http.StatusCreated)
	}))
	defer server.Close()
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	watcher := &Watcher{Paths: []string{target}, Endpoint: server.URL + "/api/v1/se/siem/ingest", AgentID: "agent-test", Token: "test-token"}
	done := make(chan error, 1)
	go func() { done <- watcher.Run(ctx, nil) }()
	// Give the watcher time to subscribe before the first test write.
	time.Sleep(50 * time.Millisecond)
	content := []byte("after")
	start := time.Now()
	if err := os.WriteFile(target, content, 0600); err != nil {
		t.Fatal(err)
	}
	want := sha256.Sum256(content)
	select {
	case record := <-received:
		if elapsed := time.Since(start); elapsed >= 500*time.Millisecond {
			t.Fatalf("FIM event took %s", elapsed)
		}
		if record.Path != target || record.SHA256 != hex.EncodeToString(want[:]) {
			t.Fatalf("unexpected audit record: %+v", record)
		}
	case err := <-done:
		t.Fatalf("watcher stopped early: %v", err)
	case <-time.After(2 * time.Second):
		t.Fatal("FIM event missing")
	}
	cancel()
	if err := <-done; err != nil {
		t.Fatal(err)
	}
}

func TestWatcherRejectsUnsafeEndpoint(t *testing.T) {
	w := &Watcher{Endpoint: "http://example.org/api/v1/se/siem/ingest", AgentID: "agent-test", Token: "test-token"}
	if err := w.Run(context.Background(), nil); err == nil || !strings.Contains(err.Error(), "endpoint") {
		t.Fatalf("expected endpoint rejection, got %v", err)
	}
}

func TestWatcherDetectsAtomicReplacement(t *testing.T) {
	dir := t.TempDir()
	target := filepath.Join(dir, "shadow")
	if err := os.WriteFile(target, []byte("old"), 0600); err != nil {
		t.Fatal(err)
	}
	received := make(chan auditRecord, 4)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var event siemEvent
		if err := json.NewDecoder(r.Body).Decode(&event); err != nil {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		var record auditRecord
		if err := json.Unmarshal([]byte(event.FullLog), &record); err != nil {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		received <- record
		w.WriteHeader(http.StatusCreated)
	}))
	defer server.Close()
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	watcher := &Watcher{Paths: []string{target}, Endpoint: server.URL + "/api/v1/se/siem/ingest", AgentID: "agent-test", Token: "test-token"}
	done := make(chan error, 1)
	go func() { done <- watcher.Run(ctx, nil) }()
	time.Sleep(50 * time.Millisecond)
	replacement := filepath.Join(dir, "replacement")
	content := []byte("new")
	if err := os.WriteFile(replacement, content, 0600); err != nil {
		t.Fatal(err)
	}
	start := time.Now()
	if err := os.Rename(replacement, target); err != nil {
		t.Fatal(err)
	}
	want := sha256.Sum256(content)
	select {
	case record := <-received:
		if elapsed := time.Since(start); elapsed >= 500*time.Millisecond {
			t.Fatalf("replacement event took %s", elapsed)
		}
		if record.Path != target || record.SHA256 != hex.EncodeToString(want[:]) {
			t.Fatalf("unexpected replacement record: %+v", record)
		}
	case err := <-done:
		t.Fatalf("watcher stopped early: %v", err)
	case <-time.After(2 * time.Second):
		t.Fatal("replacement event missing")
	}
	cancel()
	if err := <-done; err != nil {
		t.Fatal(err)
	}
}

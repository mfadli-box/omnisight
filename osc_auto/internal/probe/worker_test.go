package probe

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
)

func TestWorkerSignsReport(t *testing.T) {
	target := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusOK)
	}))
	defer target.Close()
	file := filepath.Join(t.TempDir(), "targets.json")
	data, err := json.Marshal([]Target{{ID: "target-1", Type: "HTTP", Endpoint: target.URL}})
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(file, data, 0600); err != nil {
		t.Fatal(err)
	}
	secret := []byte("test-key")
	reporter := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, err := io.ReadAll(r.Body)
		if err != nil {
			t.Error(err)
			return
		}
		mac := hmac.New(sha256.New, secret)
		_, _ = mac.Write(body)
		if r.Header.Get("X-Agent-Signature") != hex.EncodeToString(mac.Sum(nil)) || r.Header.Get("X-Agent-ID") != "agent-1" {
			t.Error("invalid report authentication")
		}
		var payload report
		if err := json.Unmarshal(body, &payload); err != nil || len(payload.Results) != 1 || payload.Results[0].Status != "UP" {
			t.Errorf("invalid report: %s, %v", body, err)
		}
		w.WriteHeader(http.StatusAccepted)
	}))
	defer reporter.Close()
	worker := Worker{TargetsFile: file, ReportURL: reporter.URL, AgentID: "agent-1", Secret: secret}
	if err := worker.Cycle(context.Background()); err != nil {
		t.Fatal(err)
	}
}

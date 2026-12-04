package nginx

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"path/filepath"
	"strings"
	"testing"
)

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

func TestWorkerReportsValidationStderr(t *testing.T) {
	dir := t.TempDir()
	var got result
	client := &http.Client{Transport: roundTripFunc(func(r *http.Request) (*http.Response, error) {
		if r.Header.Get("Authorization") != "Bearer test-token" || r.Header.Get("X-Agent-ID") != "agent-1" {
			t.Error("missing agent authentication")
		}
		switch r.URL.Path {
		case "/api/v1/agent/nginx/jobs":
			body, _ := json.Marshal(Job{ID: "job-1", Name: "app.conf", Content: "candidate"})
			return &http.Response{StatusCode: http.StatusOK, Body: io.NopCloser(strings.NewReader(string(body)))}, nil
		case "/api/v1/agent/nginx/results":
			if err := json.NewDecoder(r.Body).Decode(&got); err != nil {
				t.Error(err)
			}
			return &http.Response{StatusCode: http.StatusOK, Body: io.NopCloser(strings.NewReader(""))}, nil
		default:
			return &http.Response{StatusCode: http.StatusNotFound, Body: io.NopCloser(strings.NewReader(""))}, nil
		}
	})}
	// The production URL validator permits cleartext only for explicit loopback.
	base := "http://127.0.0.1"
	runner := &fakeRunner{path: filepath.Join(dir, "app.conf"), fail: "-t"}
	worker := &Worker{JobsURL: base + "/api/v1/agent/nginx/jobs", ReportURL: base + "/api/v1/agent/nginx/results",
		AgentID: "agent-1", Token: "test-token", Client: client, Syncer: &Syncer{Directory: dir, EnabledDirectory: t.TempDir(), Runner: runner}}
	if err := worker.Cycle(context.Background()); err != nil {
		t.Fatal(err)
	}
	if got.JobID != "job-1" || got.Status != "failed" || got.Stderr == "" {
		t.Fatalf("missing validation report: %+v", got)
	}
}

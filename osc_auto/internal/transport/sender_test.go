package transport

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"sync"
	"testing"
	"time"

	"omnisight/osc_auto/internal/collector"
	"omnisight/osc_auto/internal/security"
)

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

func TestSendTelemetryRetriesWithNewSignedNonce(t *testing.T) {
	key := []byte("0123456789abcdef0123456789abcdef")
	var mu sync.Mutex
	nonces := []string{}
	handler := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, err := io.ReadAll(r.Body)
		if err != nil {
			t.Error(err)
			w.WriteHeader(500)
			return
		}
		signature, err := security.GenerateSignature([]byte("test-agent"), []byte(r.Header.Get("X-Timestamp")), []byte(r.Header.Get("X-Nonce")), body, string(key))
		if err != nil || !hmac.Equal([]byte(signature), []byte(r.Header.Get("X-Signature"))) {
			t.Error("invalid signature")
			w.WriteHeader(401)
			return
		}
		legacyHash := sha256.Sum256([]byte(r.Header.Get("X-Nonce")))
		if r.Header.Get("X-Agent-Nonce") != hex.EncodeToString(legacyHash[:]) || !security.Verify(key, "test-agent", "POST", r.URL.RequestURI(), r.Header.Get("X-Agent-Timestamp"), r.Header.Get("X-Agent-Nonce"), strings.TrimPrefix(r.Header.Get("Authorization"), "HMAC-SHA256 "), body, time.Now()) {
			t.Error("legacy signature or nonce is invalid")
			w.WriteHeader(401)
			return
		}
		var payload collector.SystemMetricsPayload
		if err := json.Unmarshal(body, &payload); err != nil || payload.AgentID != "test-agent" {
			t.Error("invalid payload")
			w.WriteHeader(400)
			return
		}
		mu.Lock()
		nonces = append(nonces, r.Header.Get("X-Nonce"))
		count := len(nonces)
		mu.Unlock()
		if count == 1 {
			w.WriteHeader(503)
			return
		}
		w.WriteHeader(204)
	})
	client, err := New("https://telemetry.example/ingest", "test-agent", key)
	if err != nil {
		t.Fatal(err)
	}
	client.HTTP = &http.Client{Transport: roundTripFunc(func(r *http.Request) (*http.Response, error) {
		recorder := &responseRecorder{header: make(http.Header)}
		handler.ServeHTTP(recorder, r)
		return &http.Response{StatusCode: recorder.status, Header: recorder.header, Body: io.NopCloser(strings.NewReader("")), Request: r}, nil
	})}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := client.SendTelemetry(ctx, collector.SystemMetricsPayload{}); err != nil {
		t.Fatal(err)
	}
	mu.Lock()
	defer mu.Unlock()
	if len(nonces) != 2 || nonces[0] == nonces[1] {
		t.Fatalf("expected distinct nonce per retry, got %v", nonces)
	}
}

type responseRecorder struct {
	header http.Header
	status int
}

func (r *responseRecorder) Header() http.Header            { return r.header }
func (r *responseRecorder) WriteHeader(status int)         { r.status = status }
func (r *responseRecorder) Write(data []byte) (int, error) { return len(data), nil }

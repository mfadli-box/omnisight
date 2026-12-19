package transport

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"omnisight/osc_auto/internal/collector"
	"omnisight/osc_auto/internal/security"
)

func TestFailoverAndRecovery(t *testing.T) {
	key := []byte("12345678901234567890123456789012")
	var primary, secondary atomic.Int32
	var calls atomic.Int32
	received := make(chan report, 10)
	server := func(code *atomic.Int32, role string) *httptest.Server {
		return httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			calls.Add(1)
			body, _ := io.ReadAll(r.Body)
			sig, _ := security.GenerateSignature([]byte("a2"), []byte(r.Header.Get("X-Timestamp")), []byte(r.Header.Get("X-Nonce")), body, string(key))
			var x report
			if json.Unmarshal(body, &x) != nil || x.ActiveEndpoint != "https://"+r.Host || x.EndpointRole != role || sig != r.Header.Get("X-Signature") {
				t.Error("invalid delivery")
			}
			if code.Load() == 204 {
				received <- x
			}
			w.WriteHeader(int(code.Load()))
		}))
	}
	a, b := server(&primary, "primary"), server(&secondary, "secondary")
	defer a.Close()
	defer b.Close()
	c, err := NewWithBackup(a.URL, b.URL, "a2", key)
	if err != nil {
		t.Fatal(err)
	}
	send := func() error {
		return c.SendTelemetry(context.Background(), collector.Metrics{Hostname: "private-host"})
	}
	primary.Store(503)
	secondary.Store(204)
	if send() == nil || calls.Load() != 0 {
		t.Fatal("untrusted TLS accepted")
	}
	c.HTTP.Transport = a.Client().Transport
	if send() != nil || len(received) != 1 || (<-received).EndpointRole != "secondary" {
		t.Fatal("backup failed")
	}
	secondary.Store(503)
	if send() == nil || len(c.pending.items) != 1 || bytes.Contains(c.pending.items[0].data, []byte("private-host")) {
		t.Fatal("expected encrypted backlog")
	}
	primary.Store(204)
	if send() != nil || len(received) != 2 || len(c.pending.items) != 0 {
		t.Fatal("recovery failed")
	}
	live, old := <-received, <-received
	if live.Buffered || !old.Buffered || live.EndpointRole != "primary" || live.SampleID == old.SampleID || !old.CollectedAt.Before(live.CollectedAt) {
		t.Fatal("invalid recovery order")
	}
	for _, code := range []int32{301, 400, 401, 403} {
		primary.Store(code)
		before := calls.Load()
		if send() == nil || calls.Load() != before+1 || len(c.pending.items) != 0 {
			t.Fatalf("unexpected fallback for %d", code)
		}
	}
}

func TestBoundedBuffer(t *testing.T) {
	var b backlog
	for i := 0; i < maxSamples+1; i++ {
		if err := b.push([]byte{byte(i)}); err != nil {
			t.Fatal(err)
		}
	}
	if len(b.items) != maxSamples {
		t.Fatal(len(b.items))
	}
	v, err := b.Open(nil, nil, b.items[0].data, nil)
	if err != nil || v[0] != 1 {
		t.Fatal("wrong eviction")
	}
	for i := range b.items {
		b.items[i].expires = time.Now().Add(-time.Minute)
	}
	c := Client{pending: b}
	c.flush(context.Background(), nil)
	if len(c.pending.items) != 0 {
		t.Fatal("expired items retained")
	}
}

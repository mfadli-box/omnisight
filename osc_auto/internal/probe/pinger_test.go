package probe

import (
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func TestHTTPAndConcurrency(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusNoContent)
	}))
	defer server.Close()
	target := Target{ID: "local", Type: "HTTP", Endpoint: server.URL, ExpectedCode: http.StatusNoContent}
	result := Check(context.Background(), target)
	if result.Status != "UP" || result.HTTPStatusCode == nil || *result.HTTPStatusCode != http.StatusNoContent {
		t.Fatalf("unexpected HTTP result: %+v", result)
	}
	targets := make([]Target, 100)
	for i := range targets {
		targets[i] = target
	}
	start := time.Now()
	results := CheckAll(context.Background(), targets)
	if elapsed := time.Since(start); elapsed >= 3*time.Second {
		t.Fatalf("100 local targets took %v", elapsed)
	}
	for i, item := range results {
		if item.Status != "UP" {
			t.Fatalf("target %d: %+v", i, item)
		}
	}
}

func TestTLSExpiryAndTargetValidation(t *testing.T) {
	server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusOK)
	}))
	defer server.Close()
	result := Check(context.Background(), Target{ID: "tls", Type: "HTTPS", Endpoint: server.URL})
	if result.Status != "DOWN" || result.SSLDaysRemaining == nil {
		t.Fatalf("expected untrusted TLS certificate with readable expiry: %+v", result)
	}
	for _, target := range []Target{
		{ID: "dns", Type: "HTTP", Endpoint: "http://example.com"},
		{ID: "user", Type: "HTTP", Endpoint: "http://user@127.0.0.1"},
		{ID: "port", Type: "TCP", Endpoint: "127.0.0.1:0"},
		{ID: "blocked-port", Type: "TCP", Endpoint: "127.0.0.1:25"},
		{ID: "shell", Type: "ICMP_PING", Endpoint: "127.0.0.1;true"},
	} {
		if _, _, _, err := parseTarget(target); err == nil {
			t.Fatalf("accepted invalid target: %+v", target)
		}
	}
	if _, _, _, err := parseTarget(Target{ID: "tcp", Type: "TCP", Endpoint: "127.0.0.1:443"}); err != nil {
		t.Fatal(err)
	}
	if strings.Contains(result.Status, "SSL_WARN") {
		t.Fatal("untrusted TLS must not report UP")
	}
}

func TestExpiryDaysAtBoundary(t *testing.T) {
	now := time.Date(2026, 12, 4, 0, 0, 0, 0, time.UTC)
	for _, tc := range []struct {
		delta time.Duration
		want  int
	}{
		{24 * time.Hour, 1},
		{24*time.Hour - time.Second, 0},
		{0, 0},
		{-time.Second, -1},
	} {
		if got := expiryDays(now.Add(tc.delta), now); got != tc.want {
			t.Fatalf("expiryDays(%v) = %d, want %d", tc.delta, got, tc.want)
		}
	}
}

package transport

import (
	"bytes"
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func TestDiagnosticRoutes(t *testing.T) {
	for _, status := range []int{200, 405, 302, 503} {
		server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.Method != "HEAD" || r.Header.Get("Authorization") != "" || r.Header.Get("X-Agent-ID") != "" || r.Header.Get("X-Signature") != "" {
				t.Error("unexpected request")
			}
			w.Header().Set("Date", time.Now().Add(-27*time.Second).UTC().Format(http.TimeFormat))
			w.Header().Set("Location", "/redirect")
			w.WriteHeader(status)
		}))
		url := server.URL + "/api/v1/telemetry/ingest"
		c, _ := New(url, "test", nil)
		var out bytes.Buffer
		if c.checkRoute(context.Background(), &out, "test", c.Endpoint) {
			t.Error("trusted unknown certificate")
		}
		c.HTTP = server.Client()
		c.HTTP.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
		out.Reset()
		ok := c.checkRoute(context.Background(), &out, "test", c.Endpoint)
		server.Close()
		if ok != (status == 200 || status == 405) || !strings.Contains(out.String(), "Periksa sumber waktu") {
			t.Fatal(out.String())
		}
	}
}

func TestRejectInvalidDiagnosticURL(t *testing.T) {
	for _, endpoint := range []string{"http://example.invalid", "https://secret@example.invalid/api/v1/telemetry/ingest", "https://example.invalid/secret", "https://example.invalid/?secret"} {
		var out bytes.Buffer
		if Diagnose(context.Background(), &out, endpoint, "") || strings.Contains(out.String(), "secret") {
			t.Fatal(out.String())
		}
	}
}

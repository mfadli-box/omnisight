package telemetry

import (
	"context"
	"encoding/json"
	"fmt"
	"log/slog"
	"net"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"golang.org/x/net/dns/dnsmessage"
)

type testBackend struct {
	monitors []Monitor
	batches  chan []Check
}

func (b testBackend) MonitoringTargets(context.Context, []Target) ([]Monitor, error) {
	return b.monitors, nil
}

func (b testBackend) SendMonitorChecks(_ context.Context, checks []Check) error {
	b.batches <- append([]Check(nil), checks...)
	return nil
}

func TestEngineBoundsConcurrencyAndDeliversApprovedChecks(t *testing.T) {
	var active, maximum, redirected atomic.Int32
	release := make(chan struct{})
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/unapproved" {
			redirected.Add(1)
			return
		}
		count := active.Add(1)
		defer active.Add(-1)
		for before := maximum.Load(); count > before && !maximum.CompareAndSwap(before, count); before = maximum.Load() {
		}
		select {
		case <-release:
		case <-r.Context().Done():
		}
		w.Header().Set("Location", "/unapproved")
		w.WriteHeader(http.StatusFound)
	}))
	defer server.Close()

	target := Target{Kind: "http", URL: server.URL}
	unapproved := Target{Kind: "http", URL: server.URL + "/unapproved"}
	backend := testBackend{batches: make(chan []Check, 4)}
	for i := range workerLimit + 4 {
		backend.monitors = append(backend.monitors, Monitor{
			Target: target, ID: fmt.Sprint(i), Interval: 30, Timeout: 5,
		})
	}
	backend.monitors = append(backend.monitors, Monitor{
		Target: unapproved, ID: "unapproved", Interval: 30, Timeout: 5,
	})
	allowlist, _ := json.Marshal([]Target{target})
	engine, err := New(backend, string(allowlist), "", slog.Default())
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()
	stopped := make(chan struct{})
	go func() {
		engine.Run(ctx)
		close(stopped)
	}()
	deadline := time.Now().Add(3 * time.Second)
	for maximum.Load() < workerLimit && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	close(release)
	if maximum.Load() != workerLimit {
		t.Fatalf("maximum concurrency = %d, expected %d", maximum.Load(), workerLimit)
	}
	seen := make(map[string]bool)
	for len(seen) < workerLimit+4 {
		select {
		case batch := <-backend.batches:
			for _, check := range batch {
				if check.ID == "" || seen[check.MonitorID] || check.MonitorID == "unapproved" ||
					!check.IsUp || check.StatusCode == nil || *check.StatusCode != 302 ||
					check.ResponseTimeMS < 0 || check.CheckedAt.IsZero() {
					t.Fatalf("unexpected check %+v", check)
				}
				seen[check.MonitorID] = true
			}
		case <-ctx.Done():
			t.Fatalf("received %d checks", len(seen))
		}
	}
	if redirected.Load() != 0 {
		t.Fatal("the HTTP probe followed a redirect")
	}
	cancel()
	select {
	case <-stopped:
	case <-time.After(time.Second):
		t.Fatal("engine did not shut down")
	}
}

func TestProbeTCPAndHTTPFailure(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusServiceUnavailable)
	}))
	defer server.Close()
	target := Target{Kind: "http", URL: server.URL}
	allowlist, _ := json.Marshal([]Target{target})
	engine, err := New(nil, string(allowlist), "", slog.Default())
	if err != nil {
		t.Fatal(err)
	}
	defer engine.http.CloseIdleConnections()
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	if up, status := engine.probe(ctx, target); up || status == nil || *status != 503 {
		t.Fatal("HTTP 503 should be down and retain its status")
	}
	tcp := Target{Kind: "tcp", URL: server.Listener.Addr().String()}
	if up, _ := engine.probe(ctx, tcp); !up {
		t.Fatal("TCP listener should be up")
	}
	server.Close()
	if up, _ := engine.probe(ctx, tcp); up {
		t.Fatal("closed TCP listener should be down")
	}
}

func TestProbeDNSLooksUpAddressAndRejectsNXDomain(t *testing.T) {
	socket, err := net.ListenPacket("udp4", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer socket.Close()
	go func() {
		var packet [512]byte
		for {
			n, peer, err := socket.ReadFrom(packet[:])
			if err != nil {
				return
			}
			var request dnsmessage.Message
			if request.Unpack(packet[:n]) != nil || len(request.Questions) != 1 {
				continue
			}
			q := request.Questions[0]
			response := dnsmessage.Message{Header: dnsmessage.Header{ID: request.ID, Response: true}, Questions: request.Questions}
			switch q.Name.String() {
			case "missing.demo.test.":
				response.RCode = dnsmessage.RCodeNameError
			case "present.demo.test.":
				if q.Type == dnsmessage.TypeAAAA {
					response.Answers = []dnsmessage.Resource{{
						Header: dnsmessage.ResourceHeader{Name: q.Name, Class: q.Class},
						Body:   &dnsmessage.AAAAResource{AAAA: [16]byte{15: 1}},
					}}
				}
			}
			reply, _ := response.Pack()
			_, _ = socket.WriteTo(reply, peer)
		}
	}()
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	resolver := socket.LocalAddr().String()
	if !resolveDNS(ctx, resolver, "present.demo.test") || resolveDNS(ctx, resolver, "missing.demo.test") {
		t.Fatal("DNS probe misclassified the AAAA answer or NXDOMAIN")
	}
}

func TestHTTPSProbeRecoveryWithTrustedCertificate(t *testing.T) {
	var status atomic.Int32
	server := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(int(status.Load()))
	}))
	defer server.Close()
	target := Target{Kind: "https", URL: server.URL}
	allowed, _ := json.Marshal([]Target{target})
	engine, err := New(nil, string(allowed), "", slog.Default())
	if err != nil {
		t.Fatal(err)
	}
	defer engine.http.CloseIdleConnections()
	// Gunakan hanya CA milik server uji dengan verifikasi nama host tetap aktif.
	engine.http.Transport.(*http.Transport).TLSClientConfig = server.Client().Transport.(*http.Transport).TLSClientConfig.Clone()
	for _, code := range []int{200, 503, 204} {
		status.Store(int32(code))
		ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		up, observed := engine.probe(ctx, target)
		cancel()
		if up != (code != 503) || observed == nil || *observed != code {
			t.Fatalf("unexpected HTTPS result for %d", code)
		}
	}
}

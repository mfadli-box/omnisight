package ipam

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"io"
	"net/http"
	"net/netip"
	"os"
	"path/filepath"
	"testing"
	"time"
)

type fakeSource struct{ entries []Neighbor }

func (f fakeSource) Neighbors(context.Context) ([]Neighbor, error) { return f.entries, nil }

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

func TestARPAndNDPDiscovery(t *testing.T) {
	arp := []byte("IP address HW type Flags HW address Mask Device\n192.0.2.10 0x1 0x2 aa:bb:cc:dd:ee:01 * eth0\n192.0.2.11 0x1 0x0 00:00:00:00:00:00 * eth0\n")
	entries := append(parseARP(arp), parseNeighbors([]byte("2001:db8::10 dev eth0 lladdr aa:bb:cc:dd:ee:02 REACHABLE\n2001:db8::11 dev eth0 lladdr aa:bb:cc:dd:ee:03 STALE\n"))...)
	if scoped, ok := parseNeighbor("fe80::1%12", "aa-bb-cc-dd-ee-04"); !ok || scoped.IP.String() != "fe80::1" {
		t.Fatalf("scoped IPv6 neighbor was not normalized: %+v", scoped)
	}
	if len(entries) != 2 {
		t.Fatalf("expected 2 active neighbors, got %d", len(entries))
	}
	subnets := []Subnet{{ID: "subnet-v4", CIDR: "192.0.2.0/24", Known: []Device{{IP: "192.0.2.10", MAC: "aa-bb-cc-dd-ee-01"}}}, {ID: "subnet-v6", CIDR: "2001:db8::/64"}}
	rogues, err := FindRogues(entries, subnets)
	if err != nil || len(rogues) != 1 || rogues[0].Reason != "UNKNOWN_IP" || rogues[0].IPAddress != "2001:db8::10" {
		t.Fatalf("unexpected rogues: %+v, %v", rogues, err)
	}
	entries = append(entries, Neighbor{IP: netip.MustParseAddr("192.0.2.10"), MAC: "aa:bb:cc:dd:ee:ff"})
	rogues, err = FindRogues(entries, subnets)
	if err != nil || len(rogues) != 2 || rogues[0].Reason != "MAC_MISMATCH" {
		t.Fatalf("expected MAC mismatch: %+v, %v", rogues, err)
	}
}

func TestWorkerSignedReportAndFastScan(t *testing.T) {
	path := filepath.Join(t.TempDir(), "inventory.json")
	inventory := []Subnet{{ID: "subnet-v4", CIDR: "192.0.2.0/24"}}
	data, _ := json.Marshal(inventory)
	if err := os.WriteFile(path, data, 0600); err != nil {
		t.Fatal(err)
	}
	secret := []byte("test-only-key")
	client := &http.Client{Transport: roundTripFunc(func(r *http.Request) (*http.Response, error) {
		body, err := io.ReadAll(io.LimitReader(r.Body, 1<<20))
		if err != nil {
			t.Errorf("read report: %v", err)
		}
		mac := hmac.New(sha256.New, secret)
		_, _ = mac.Write(body)
		if r.Header.Get("X-Agent-Signature") != hex.EncodeToString(mac.Sum(nil)) {
			t.Error("invalid report signature")
		}
		var report report
		if err := json.Unmarshal(body, &report); err != nil || len(report.Observations) != 1 || report.Observations[0].Reason != "UNKNOWN_IP" {
			t.Errorf("unexpected report: %+v, %v", report, err)
		}
		return &http.Response{StatusCode: http.StatusAccepted, Body: io.NopCloser(http.NoBody), Header: make(http.Header)}, nil
	})}
	worker := Worker{InventoryFile: path, ReportURL: "http://127.0.0.1/ipam/report", AgentID: "agent-test", Secret: secret, Client: client,
		Source: fakeSource{[]Neighbor{{IP: netip.MustParseAddr("192.0.2.42"), MAC: "aa:bb:cc:dd:ee:42"}}}}
	start := time.Now()
	if err := worker.Cycle(context.Background()); err != nil {
		t.Fatal(err)
	}
	if elapsed := time.Since(start); elapsed >= 5*time.Second {
		t.Fatalf("/24 discovery exceeded 5 seconds: %s", elapsed)
	}
}

func TestSubnet24ComparisonUnderFiveSeconds(t *testing.T) {
	entries := make([]Neighbor, 0, 254)
	for i := 1; i <= 254; i++ {
		entries = append(entries, Neighbor{IP: netip.AddrFrom4([4]byte{192, 0, 2, byte(i)}), MAC: "aa:bb:cc:dd:ee:01"})
	}
	start := time.Now()
	rogues, err := FindRogues(entries, []Subnet{{ID: "subnet-v4", CIDR: "192.0.2.0/24"}})
	if err != nil || len(rogues) != 254 {
		t.Fatalf("unexpected /24 result: %d, %v", len(rogues), err)
	}
	if elapsed := time.Since(start); elapsed >= 5*time.Second {
		t.Fatalf("/24 comparison exceeded 5 seconds: %s", elapsed)
	}
}

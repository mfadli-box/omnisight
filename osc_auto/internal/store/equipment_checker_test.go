package store

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

const (
	storeID = "11111111-1111-4111-8111-111111111111"
	posID   = "22222222-2222-4222-8222-222222222222"
	edcID   = "33333333-3333-4333-8333-333333333333"
)

func TestCheckEquipment(t *testing.T) {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()
	usb := filepath.Join(t.TempDir(), "printer")
	if err := os.WriteFile(usb, nil, 0600); err != nil {
		t.Fatal(err)
	}
	targets := []Target{
		{TargetID: "pos-1", StoreID: storeID, EquipmentID: posID, Kind: "POS_PC", Transport: "TCP", Address: listener.Addr().String()},
		{TargetID: "edc-1", StoreID: storeID, EquipmentID: edcID, Kind: "EDC", BankName: "BCA", Transport: "TCP", Address: listener.Addr().String()},
		{TargetID: "printer-1", StoreID: storeID, EquipmentID: posID, Kind: "PRINTER", Transport: "USB", DevicePath: usb},
		{TargetID: "scanner-1", StoreID: storeID, EquipmentID: posID, Kind: "SCANNER", Transport: "USB", DevicePath: usb + "-missing"},
	}
	for _, target := range targets {
		if err := target.validate(); err != nil {
			t.Fatalf("validate %s: %v", target.TargetID, err)
		}
	}
	results := CheckAll(context.Background(), targets)
	for i, want := range []string{"ONLINE", "ONLINE", "ONLINE", "OFFLINE"} {
		if results[i].Status != want || results[i].TargetID != targets[i].TargetID {
			t.Fatalf("result %d: %+v, want %s", i, results[i], want)
		}
	}
}

func TestWorkerReportAndValidation(t *testing.T) {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	address := listener.Addr().String()
	listener.Close()
	target := Target{TargetID: "edc-bri", StoreID: storeID, EquipmentID: edcID,
		Kind: "EDC", BankName: "BRI", Transport: "TCP", Address: address}
	file := filepath.Join(t.TempDir(), "targets.json")
	data, _ := json.Marshal([]Target{target})
	if err := os.WriteFile(file, data, 0600); err != nil {
		t.Fatal(err)
	}
	secret := []byte("test-signing-key")
	var received report
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		mac := hmac.New(sha256.New, secret)
		_, _ = mac.Write(body)
		if r.Header.Get("X-Agent-ID") != "agent-1" || !hmac.Equal([]byte(r.Header.Get("X-Agent-Signature")), []byte(hex.EncodeToString(mac.Sum(nil)))) {
			t.Error("missing or invalid agent signature")
		}
		if err := json.Unmarshal(body, &received); err != nil {
			t.Error(err)
		}
		w.WriteHeader(http.StatusAccepted)
	}))
	defer server.Close()
	worker := Worker{TargetsFile: file, ReportURL: server.URL, AgentID: "agent-1", Secret: secret}
	if err := worker.Cycle(context.Background()); err != nil {
		t.Fatal(err)
	}
	if len(received.Results) != 1 || received.Results[0].Status != "OFFLINE" || received.Results[0].EquipmentID != edcID {
		t.Fatalf("unexpected report: %+v", received)
	}
	worker.ReportURL = "http://example.com/report"
	if err := worker.Cycle(context.Background()); err == nil {
		t.Fatal("cleartext remote report URL accepted")
	}
	bad := strings.Replace(string(data), address, "example.com:443", 1)
	if err := os.WriteFile(file, []byte(bad), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := LoadTargets(file); err == nil {
		t.Fatal("DNS name in target accepted")
	}
}

func TestCheckDeadline(t *testing.T) {
	if CheckTimeout >= 30*time.Second {
		t.Fatal("equipment check timeout exceeds detection deadline")
	}
}

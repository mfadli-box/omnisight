//go:build linux

package container

import (
	"bufio"
	"net"
	"strings"
	"testing"
	"time"
)

func TestPAMGuacamoleHandshakeKeepsCredentialsOnServer(t *testing.T) {
	bridge, daemon := net.Pipe()
	defer bridge.Close()
	defer daemon.Close()
	_ = bridge.SetDeadline(time.Now().Add(time.Second))
	_ = daemon.SetDeadline(time.Now().Add(time.Second))
	pin := "sha256:" + strings.Repeat("ab:", 31) + "ab"
	info := workspaceBootstrap{
		RDPCertificate: pin,
		Credential: &struct {
			Username string `json:"username"`
			Password string `json:"password"`
		}{Username: "rédacteur", Password: "fixture-secret"},
	}
	negotiated := make(chan []string, 1)
	go func() {
		reader := bufio.NewReader(daemon)
		_, _ = readGuac(reader)
		_, _ = daemon.Write([]byte(guacMessage("args", "VERSION_1_5_0", "hostname", "port",
			"username", "password", "cert-fingerprints", "ignore-cert")))
		for {
			instruction, err := readGuac(reader)
			if err != nil {
				negotiated <- nil
				return
			}
			if instruction[0] == "connect" {
				negotiated <- instruction
				break
			}
		}
		_, _ = daemon.Write([]byte(guacMessage("ready", "fixture")))
	}()
	if err := guacHandshake(bridge, bufio.NewReader(bridge), info, 12345); err != nil {
		t.Fatal(err)
	}
	values := <-negotiated
	if len(values) != 8 || values[2] != "127.0.0.1" || values[3] != "12345" ||
		values[4] != "rédacteur" || values[5] != "fixture-secret" || values[6] != pin || values[7] != "false" {
		t.Fatal("unexpected Guacamole handshake arguments")
	}
}

func TestPAMBrowserOriginIsFixedHTTPSAuthority(t *testing.T) {
	for _, tc := range []struct {
		origin string
		port   uint16
		valid  bool
	}{
		{"https://internal.example.test", 443, true},
		{"https://internal.example.test:8443", 8443, true},
		{"https://user@internal.example.test", 443, false},
		{"https://internal.example.test/path", 443, false},
		{"https://internal.example.test:8443", 443, false},
		{"http://internal.example.test", 443, false},
	} {
		if got := validBrowserOrigin(tc.origin, tc.port); got != tc.valid {
			t.Errorf("validation of %s = %v", tc.origin, got)
		}
	}
}

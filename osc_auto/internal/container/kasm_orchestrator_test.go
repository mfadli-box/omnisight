//go:build linux

package container

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net"
	"net/http"
	"net/netip"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"
)

func TestWorkspaceDockerLifecycle(t *testing.T) {
	dir, err := os.MkdirTemp("", "pm01-")
	if err != nil {
		t.Fatal(err)
	}
	defer os.RemoveAll(dir)
	const company = "11111111-1111-1111-1111-111111111111"
	const sessionID = "22222222-2222-2222-2222-222222222222"
	socket := filepath.Join(dir, "control")
	engine := filepath.Join(dir, "engine")
	work := filepath.Join(dir, "work")
	listener, err := net.Listen("unix", engine)
	if err != nil {
		t.Fatal(err)
	}
	var mu sync.Mutex
	clean := make(chan struct{})
	var commands []string
	var dockerConfig []byte
	server := &http.Server{Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		commands = append(commands, r.Method+" "+r.URL.Path)
		mu.Unlock()
		switch {
		case r.Method == "GET":
			_, _ = io.WriteString(w, "[]")
		case r.URL.Path == "/containers/create":
			mu.Lock()
			dockerConfig, _ = io.ReadAll(r.Body)
			mu.Unlock()
			_ = json.NewEncoder(w).Encode(map[string]string{"Id": strings.Repeat("a", 64)})
		case strings.HasSuffix(r.URL.Path, "/start"):
			go func() {
				connection, err := net.Dial("unix", filepath.Join(work, sessionID, "control.sock"))
				if err != nil {
					t.Error(err)
					return
				}
				defer connection.Close()
				kind, data, err := readFrame(connection)
				if err != nil || kind != 0 || !bytes.Contains(data, []byte("fixture-only")) {
					t.Error("credential did not arrive on the private bootstrap frame")
					return
				}
				if writeFrame(connection, 0, []byte("ready")) != nil {
					return
				}
				kind, data, err = readFrame(connection)
				if err == nil {
					_ = writeFrame(connection, kind, data)
				}
			}()
		case r.Method == "DELETE" && strings.HasPrefix(r.URL.Path, "/networks/pam-"):
			close(clean)
		}
	})}
	go func() { _ = server.Serve(listener) }()
	defer server.Close()
	ctx, cancel := context.WithCancel(context.Background())
	result := make(chan error, 1)
	go func() {
		result <- Run(ctx, Config{
			Socket: socket, DockerSocket: engine, WorkspaceDir: work, Owner: company, IdleSeconds: 10,
			Images:  map[string]string{"ssh": "sha256:" + strings.Repeat("b", 64)},
			Targets: []Target{{Company: company, Protocol: "ssh", IP: netip.MustParseAddr("192.0.2.10"), Port: 22, SSHHostKey: "pinned"}},
		})
	}()
	defer func() {
		cancel()
		if err := <-result; err != nil {
			t.Error(err)
		}
	}()
	wait := time.Now().Add(3 * time.Second)
	for {
		if _, err := os.Stat(socket); err == nil {
			break
		}
		if time.Now().After(wait) {
			t.Fatal("orchestrator did not start")
		}
		time.Sleep(10 * time.Millisecond)
	}
	client := http.Client{Transport: &http.Transport{DialContext: func(ctx context.Context, _, _ string) (net.Conn, error) {
		return (&net.Dialer{}).DialContext(ctx, "unix", socket)
	}}}
	const body = `{"company_id":"` + company + `","session_id":"` + sessionID + `","protocol":"ssh","host_ip":"192.0.2.10","port":22,"credential":{"username":"fixture","password":"fixture-only"}}`
	for _, tc := range []struct {
		input  string
		status int
	}{
		{strings.Replace(body, "192.0.2.10", "192.0.2.11", 1), http.StatusForbidden},
		{body, http.StatusOK},
	} {
		resp, err := client.Post("http://localhost/sessions", "application/json", strings.NewReader(tc.input))
		if err != nil {
			t.Fatal(err)
		}
		resp.Body.Close()
		if resp.StatusCode != tc.status {
			t.Fatalf("status %d, want %d", resp.StatusCode, tc.status)
		}
	}
	conn, err := net.Dial("unix", socket)
	if err != nil {
		t.Fatal(err)
	}
	defer conn.Close()
	_ = conn.SetDeadline(time.Now().Add(3 * time.Second))
	_, _ = io.WriteString(conn, "GET /sessions/"+sessionID+"/bridge HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: omnisight-pam\r\n\r\n")
	reader := bufio.NewReader(conn)
	res, err := http.ReadResponse(reader, nil)
	if err != nil || res.StatusCode != http.StatusSwitchingProtocols {
		t.Fatalf("bridge: %v", err)
	}
	if err := writeFrame(conn, 2, []byte("terminal")); err != nil {
		t.Fatal(err)
	}
	kind, data, err := readFrame(reader)
	if err != nil || kind != 2 || string(data) != "terminal" {
		t.Fatal("terminal did not round trip")
	}
	select {
	case <-clean:
	case <-time.After(3 * time.Second):
		t.Fatal("disconnect did not remove Docker resources")
	}
	mu.Lock()
	defer mu.Unlock()
	if bytes.Contains(dockerConfig, []byte("fixture-only")) ||
		!bytes.Contains(dockerConfig, []byte(`"ReadonlyRootfs":true`)) ||
		!bytes.Contains(dockerConfig, []byte(`"NetworkMode":"pam-`+sessionID+`"`)) {
		t.Fatal("unexpected workspace security configuration")
	}
	if len(commands) < 7 {
		t.Fatalf("Docker lifecycle incomplete: %v", commands)
	}
}

func TestBridgeClosesOnUserIdleEvenWhenAdapterSendsOutput(t *testing.T) {
	bridge, client := net.Pipe()
	adapter, workspace := net.Pipe()
	defer client.Close()
	defer workspace.Close()
	done := make(chan struct{})
	go func() {
		proxyFrames(context.Background(), bridge, bufio.NewReader(bridge), adapter, "ssh", 80*time.Millisecond)
		close(done)
	}()
	go func() {
		for {
			if writeFrame(workspace, 2, []byte("output")) != nil {
				return
			}
			time.Sleep(10 * time.Millisecond)
		}
	}()
	go func() {
		for {
			if _, _, err := readFrame(client); err != nil {
				return
			}
		}
	}()
	select {
	case <-done:
	case <-time.After(time.Second):
		t.Fatal("idle connection was not closed")
	}
}

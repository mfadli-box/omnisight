//go:build linux

package container

import (
	"bufio"
	"bytes"
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"regexp"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"
)

var rdpFingerprint = regexp.MustCompile(`^sha256:([a-fA-F0-9]{2}:){31}[a-fA-F0-9]{2}$`)

func validBrowserOrigin(origin string, port uint16) bool {
	u, err := url.Parse(origin)
	if err != nil || u.Scheme != "https" || u.User != nil || u.Hostname() == "" || u.Path != "" ||
		u.RawQuery != "" || u.Fragment != "" || u.ForceQuery {
		return false
	}
	return browserAuthority(u) == net.JoinHostPort(u.Hostname(), strconv.Itoa(int(port)))
}

func browserAuthority(u *url.URL) string {
	port := u.Port()
	if port == "" {
		port = "443"
	}
	return net.JoinHostPort(u.Hostname(), port)
}

func runBrowser(control net.Conn, origin string) error {
	site, err := url.Parse(origin)
	if err != nil || site.Scheme != "https" || site.Hostname() == "" || site.User != nil {
		return errors.New("invalid browser origin")
	}
	vnc, err := dialLocal("127.0.0.1:5900")
	if err != nil {
		return err
	}
	defer vnc.Close()
	proxy, err := net.Listen("tcp4", "127.0.0.1:18080")
	if err != nil {
		return err
	}
	defer proxy.Close()
	server := &http.Server{ReadHeaderTimeout: time.Second, MaxHeaderBytes: 8192, Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodConnect || !strings.EqualFold(r.Host, browserAuthority(site)) {
			w.WriteHeader(http.StatusForbidden)
			return
		}
		peer, err := net.DialTimeout("unix", workspacePath+"/target.sock", 5*time.Second)
		if err != nil {
			w.WriteHeader(http.StatusBadGateway)
			return
		}
		defer peer.Close()
		conn, buffered, err := http.NewResponseController(w).Hijack()
		if err != nil {
			return
		}
		defer conn.Close()
		if _, err := buffered.WriteString("HTTP/1.1 200 Connection Established\r\n\r\n"); err != nil {
			return
		}
		if buffered.Flush() != nil {
			return
		}
		link(conn, buffered.Reader, peer)
	})}
	go func() { _ = server.Serve(proxy) }()
	defer server.Close()
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	chrome := exec.CommandContext(ctx, "/usr/bin/chromium",
		"--user-data-dir=/tmp/pm01-chromium", "--no-first-run", "--kiosk",
		"--proxy-server=http://127.0.0.1:18080", "--proxy-bypass-list=<-loopback>",
		"--disable-background-networking", "--disable-quic", "--disable-sync", "--disable-setuid-sandbox",
		"--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0", origin)
	chrome.Env = append(os.Environ(), "HOME=/tmp")
	if err := chrome.Start(); err != nil {
		return err
	}
	finished := make(chan error, 1)
	go func() { finished <- chrome.Wait() }()
	configured := time.NewTimer(10 * time.Second)
	defer configured.Stop()
	poll := time.NewTicker(100 * time.Millisecond)
	defer poll.Stop()
startup:
	for {
		select {
		case <-finished:
			return errors.New("Chromium failed to start")
		case <-configured.C:
			return errors.New("Chromium start timed out")
		case <-poll.C:
			if _, err := os.Stat("/tmp/pm01-chromium/DevToolsActivePort"); err == nil {
				break startup
			}
		}
	}
	if err := writeFrame(control, 0, []byte("ready")); err != nil {
		return err
	}
	_ = control.SetDeadline(time.Time{})
	go receiveFrames(control, vnc)
	go func() { <-finished; _ = vnc.Close() }()
	_, err = io.Copy(&terminalOutput{connection: control}, vnc)
	return err
}

func dialLocal(address string) (net.Conn, error) {
	end := time.Now().Add(5 * time.Second)
	for {
		conn, err := net.DialTimeout("tcp4", address, time.Second)
		if err == nil || time.Now().After(end) {
			return conn, err
		}
		time.Sleep(100 * time.Millisecond)
	}
}

func link(downstream net.Conn, reader io.Reader, upstream net.Conn) {
	done := make(chan struct{})
	go func() {
		_, _ = io.Copy(upstream, reader)
		upstream.Close()
		close(done)
	}()
	_, _ = io.Copy(downstream, upstream)
	downstream.Close()
	<-done
}

func receiveFrames(control, target net.Conn) {
	defer target.Close()
	for {
		kind, data, err := readFrame(control)
		if err != nil || kind != 2 {
			return
		}
		if _, err = target.Write(data); err != nil {
			return
		}
	}
}

func runRDP(control net.Conn, config workspaceBootstrap) error {
	if !rdpFingerprint.MatchString(config.RDPCertificate) {
		return errors.New("RDP certificate fingerprint is required")
	}
	// guacd can dial only this loopback relay, which has a fixed remote on the orchestrator.
	listener, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		return err
	}
	defer listener.Close()
	go func() {
		conn, err := listener.Accept()
		if err != nil {
			return
		}
		defer conn.Close()
		peer, err := net.DialTimeout("unix", workspacePath+"/target.sock", 5*time.Second)
		if err != nil {
			return
		}
		defer peer.Close()
		link(conn, conn, peer)
	}()
	guacd, err := dialLocal("127.0.0.1:4822")
	if err != nil {
		return err
	}
	defer guacd.Close()
	_ = guacd.SetDeadline(time.Now().Add(15 * time.Second))
	reader := bufio.NewReader(guacd)
	if err := guacHandshake(guacd, reader, config, listener.Addr().(*net.TCPAddr).Port); err != nil {
		return err
	}
	config.Credential.Password = ""
	_ = guacd.SetDeadline(time.Time{})
	if err := writeFrame(control, 0, []byte("ready")); err != nil {
		return err
	}
	_ = control.SetDeadline(time.Time{})
	go receiveGuac(control, guacd)
	for {
		fields, err := readGuac(reader)
		if err != nil {
			return err
		}
		if fields[0] == "error" || fields[0] == "require" {
			return errors.New("RDP connection rejected")
		}
		if err := writeFrame(control, 1, []byte(guacMessage(fields...))); err != nil {
			return err
		}
	}
}

func guacHandshake(w io.Writer, reader *bufio.Reader, config workspaceBootstrap, relayPort int) error {
	if _, err := io.WriteString(w, guacMessage("select", "rdp")); err != nil {
		return err
	}
	args, err := readGuac(reader)
	if err != nil || len(args) < 3 || args[0] != "args" || args[1] != "VERSION_1_5_0" {
		return errors.New("guacd protocol 1.5.0 required")
	}
	values := map[string]string{
		"hostname": "127.0.0.1", "port": strconv.Itoa(relayPort), "security": "nla",
		"username": config.Credential.Username, "password": config.Credential.Password,
		"cert-fingerprints": config.RDPCertificate, "ignore-cert": "false",
		"disable-copy": "true", "disable-paste": "true",
	}
	connect := []string{"connect", args[1]}
	for _, arg := range args[2:] {
		connect = append(connect, values[arg])
	}
	if !contains(args, "cert-fingerprints") {
		return errors.New("guacd certificate pinning unavailable")
	}
	msg := guacMessage("size", "1280", "800", "96") + guacMessage("audio") + guacMessage("video") +
		guacMessage("image", "image/png", "image/jpeg") + guacMessage(connect...)
	if _, err := io.WriteString(w, msg); err != nil {
		return err
	}
	ready, err := readGuac(reader)
	if err != nil || ready[0] != "ready" {
		return errors.New("guacd did not become ready")
	}
	return nil
}

func contains(values []string, target string) bool {
	for _, value := range values {
		if value == target {
			return true
		}
	}
	return false
}

func receiveGuac(control, target net.Conn) {
	defer target.Close()
	for {
		kind, data, err := readFrame(control)
		if err != nil || kind != 1 {
			return
		}
		reader := bufio.NewReader(bytes.NewReader(data))
		for {
			fields, err := readGuac(reader)
			if err == io.EOF {
				break
			}
			if err != nil || !contains([]string{"key", "mouse", "sync", "size", "nop", "disconnect", "ack", "touch"}, fields[0]) {
				return
			}
			if _, err = io.WriteString(target, guacMessage(fields...)); err != nil {
				return
			}
		}
	}
}

func guacMessage(fields ...string) string {
	var out strings.Builder
	for i, value := range fields {
		if i != 0 {
			out.WriteByte(',')
		}
		fmt.Fprintf(&out, "%d.%s", utf8.RuneCountInString(value), value)
	}
	out.WriteByte(';')
	return out.String()
}

func readGuac(reader *bufio.Reader) ([]string, error) {
	fields := make([]string, 0, 8)
	total := 0
	for len(fields) < 256 {
		var size int
		for digits := 0; ; digits++ {
			b, err := reader.ReadByte()
			if err == io.EOF && len(fields) == 0 && digits == 0 {
				return nil, io.EOF
			}
			if err != nil {
				return nil, io.ErrUnexpectedEOF
			}
			if b == '.' && digits > 0 {
				break
			}
			if b < '0' || b > '9' || digits >= 5 {
				return nil, errors.New("invalid Guacamole element length")
			}
			size = size*10 + int(b-'0')
		}
		var element strings.Builder
		for i := 0; i < size; i++ {
			r, n, err := reader.ReadRune()
			total += n
			if err != nil || total > maxFrame || (r == utf8.RuneError && n == 1) {
				return nil, errors.New("invalid Guacamole element")
			}
			element.WriteRune(r)
		}
		fields = append(fields, element.String())
		delimiter, err := reader.ReadByte()
		if err != nil {
			return nil, err
		}
		if delimiter == ';' {
			return fields, nil
		}
		if delimiter != ',' {
			break
		}
	}
	return nil, errors.New("invalid Guacamole instruction")
}

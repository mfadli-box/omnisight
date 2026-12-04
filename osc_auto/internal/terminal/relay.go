package terminal

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"crypto/tls"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os/exec"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/gorilla/websocket"
)

// Relay initiates an authenticated outbound connection to a trusted backend.
// The backend must authorize the operator, host, and session before sending start.
type Relay struct {
	Endpoint string
	AgentID  string
	Token    string
	mu       sync.Mutex
	seen     map[string]int64
}

type frame struct {
	Type      string `json:"type"`
	Profile   string `json:"profile,omitempty"`
	Nonce     string `json:"nonce,omitempty"`
	IssuedAt  int64  `json:"issued_at,omitempty"`
	Signature string `json:"signature,omitempty"`
	Data      string `json:"data,omitempty"`
	Stream    string `json:"stream,omitempty"`
	Cols      uint16 `json:"cols,omitempty"`
	Rows      uint16 `json:"rows,omitempty"`
	Code      int    `json:"code,omitempty"`
	Error     string `json:"error,omitempty"`
}

type writer struct {
	mu   sync.Mutex
	conn *websocket.Conn
}

type outputStream struct {
	name   string
	reader io.Reader
}

type terminalIO struct {
	input      io.Writer
	outputs    []outputStream
	eof        func() error
	resize     func(uint16, uint16) error
	afterStart func()
	close      func()
}

func (w *writer) send(f frame) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	_ = w.conn.SetWriteDeadline(time.Now().Add(5 * time.Second))
	return w.conn.WriteJSON(f)
}

func validateEndpoint(raw string) error {
	u, err := url.Parse(raw)
	if err != nil || u.Scheme != "wss" || u.Hostname() == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" {
		return errors.New("terminal endpoint must be a wss URL without credentials or fragment")
	}
	return nil
}

func (r *Relay) Run(ctx context.Context, report func(error)) error {
	if err := validateEndpoint(r.Endpoint); err != nil {
		return err
	}
	if r.AgentID == "" || r.Token == "" {
		return errors.New("agent identity is required")
	}
	if report == nil {
		report = func(error) {}
	}
	backoff := time.Second
	for ctx.Err() == nil {
		dialer := websocket.Dialer{HandshakeTimeout: 5 * time.Second,
			TLSClientConfig: &tls.Config{MinVersion: tls.VersionTLS12}}
		headers := http.Header{"Authorization": {"Bearer " + r.Token}, "X-Agent-ID": {r.AgentID}}
		conn, _, err := dialer.DialContext(ctx, r.Endpoint, headers)
		if err == nil {
			backoff = time.Second
			err = r.serve(ctx, conn)
			conn.Close()
		}
		if ctx.Err() != nil {
			break
		}
		report(fmt.Errorf("terminal relay disconnected: %w", err))
		select {
		case <-ctx.Done():
		case <-time.After(backoff):
		}
		if backoff < 30*time.Second {
			backoff *= 2
		}
	}
	return nil
}

func (r *Relay) serve(ctx context.Context, conn *websocket.Conn) error {
	conn.SetReadLimit(64 << 10)
	w := &writer{conn: conn}
	// The first frame starts one bounded process. Subsequent frames carry stdin.
	var start frame
	if err := conn.ReadJSON(&start); err != nil {
		return err
	}
	if start.Type != "start" {
		return errors.New("first terminal frame must be start")
	}
	if err := r.verifyStart(start); err != nil {
		_ = w.send(frame{Type: "error", Error: "session authorization denied"})
		return err
	}
	path, args, err := approvedCommand(start.Profile)
	if err != nil {
		_ = w.send(frame{Type: "error", Error: "command profile denied"})
		return err
	}
	sessionCtx, cancel := context.WithTimeout(ctx, 5*time.Minute)
	defer cancel()
	cmd := exec.CommandContext(sessionCtx, path, args...)
	cmd.Env = []string{"PATH=/usr/bin:/bin", "LANG=C", "LC_ALL=C", "TERM=dumb"}
	cleanup, err := prepareIsolation(cmd)
	if err != nil {
		_ = w.send(frame{Type: "error", Error: "isolation unavailable"})
		return err
	}
	defer cleanup()
	ioSession, err := configureIO(cmd)
	if err != nil {
		return err
	}
	defer ioSession.close()
	if err := cmd.Start(); err != nil {
		_ = w.send(frame{Type: "error", Error: "process start failed"})
		return err
	}
	ioSession.afterStart()
	if err := attachIsolation(cmd); err != nil {
		_ = cmd.Process.Kill()
		_ = cmd.Wait()
		_ = w.send(frame{Type: "error", Error: "isolation unavailable"})
		return err
	}
	var streams sync.WaitGroup
	var outputBytes atomic.Int64
	streams.Add(len(ioSession.outputs))
	for _, output := range ioSession.outputs {
		go func() {
			defer streams.Done()
			streamOutput(w, output.name, output.reader, &outputBytes, cancel)
		}()
	}
	exit := make(chan error, 1)
	go func() { streams.Wait(); exit <- cmd.Wait() }()
	processDone := false
	defer func() {
		cancel()
		if !processDone {
			_ = cmd.Process.Kill()
			<-exit
		}
	}()
	read := make(chan frame, 1)
	readErr := make(chan error, 1)
	go func() {
		for {
			var f frame
			if err := conn.ReadJSON(&f); err != nil {
				readErr <- err
				return
			}
			select {
			case read <- f:
			case <-sessionCtx.Done():
				return
			}
		}
	}()
	for {
		select {
		case f := <-read:
			switch f.Type {
			case "input":
				data, err := base64.StdEncoding.DecodeString(f.Data)
				if err != nil || len(data) > 32<<10 {
					cancel()
					return errors.New("invalid terminal input")
				}
				if _, err := ioSession.input.Write(data); err != nil {
					return err
				}
			case "eof":
				_ = ioSession.eof()
			case "resize":
				if f.Cols == 0 || f.Rows == 0 || f.Cols > 500 || f.Rows > 300 {
					return errors.New("invalid terminal size")
				}
				if err := ioSession.resize(f.Cols, f.Rows); err != nil {
					return err
				}
			default:
				cancel()
				return errors.New("unsupported terminal frame")
			}
		case err := <-exit:
			processDone = true
			code := 0
			if err != nil {
				code = 1
				var exitErr *exec.ExitError
				if errors.As(err, &exitErr) {
					code = exitErr.ExitCode()
				}
			}
			return w.send(frame{Type: "exit", Code: code})
		case err := <-readErr:
			cancel()
			return err
		case <-sessionCtx.Done():
			return sessionCtx.Err()
		}
	}
}

func (r *Relay) verifyStart(f frame) error {
	nonce, err := hex.DecodeString(f.Nonce)
	if err != nil || len(nonce) != 16 || f.Nonce != hex.EncodeToString(nonce) || f.IssuedAt < time.Now().Add(-30*time.Second).Unix() ||
		f.IssuedAt > time.Now().Add(30*time.Second).Unix() {
		return errors.New("invalid terminal start timestamp or nonce")
	}
	sig, err := base64.StdEncoding.DecodeString(f.Signature)
	if err != nil {
		return errors.New("invalid terminal signature")
	}
	mac := hmac.New(sha256.New, []byte(r.Token))
	_, _ = fmt.Fprintf(mac, "%s\n%s\n%s\n%d", r.AgentID, f.Profile, f.Nonce, f.IssuedAt)
	if !hmac.Equal(mac.Sum(nil), sig) {
		return errors.New("terminal signature mismatch")
	}
	r.mu.Lock()
	defer r.mu.Unlock()
	if r.seen == nil {
		r.seen = make(map[string]int64)
	}
	for key, timestamp := range r.seen {
		if timestamp < time.Now().Add(-30*time.Second).Unix() {
			delete(r.seen, key)
		}
	}
	if _, duplicate := r.seen[f.Nonce]; duplicate || len(r.seen) >= 1024 {
		return errors.New("terminal nonce replay or capacity exceeded")
	}
	r.seen[f.Nonce] = f.IssuedAt
	return nil
}

func streamOutput(w *writer, stream string, src io.Reader, total *atomic.Int64, cancel context.CancelFunc) {
	buf := make([]byte, 4096)
	for {
		n, err := src.Read(buf)
		if n > 0 {
			if total.Add(int64(n)) > 8<<20 {
				cancel()
				return
			}
			if sendErr := w.send(frame{Type: "output", Stream: stream, Data: base64.StdEncoding.EncodeToString(buf[:n])}); sendErr != nil {
				cancel()
				return
			}
		}
		if err != nil {
			return
		}
	}
}

func approvedCommand(profile string) (string, []string, error) {
	if strings.ContainsAny(profile, " \t\r\n/\\;&|$`(){}") {
		return "", nil, errors.New("invalid command profile")
	}
	return platformCommand(profile)
}

package pam

import (
	"context"
	"crypto/ed25519"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"crypto/tls"
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"net"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"time"

	"github.com/gorilla/websocket"
)

const sessionLifetime = 30 * time.Minute

// Tunnel connects an approved local service to the PAM gateway. Targets must be
// configured locally; the gateway cannot choose an arbitrary host or port.
type Tunnel struct {
	Endpoint string
	AgentID  string
	Token    string
	Targets  map[string]string // protocol (SSH or RDP) -> loopback host:port
	mu       sync.Mutex
	seen     map[string]time.Time
}

type frame struct {
	Type      string `json:"type"`
	Session   string `json:"session,omitempty"`
	Protocol  string `json:"protocol,omitempty"`
	Nonce     string `json:"nonce,omitempty"`
	IssuedAt  int64  `json:"issued_at,omitempty"`
	Challenge string `json:"challenge,omitempty"`
	Signature string `json:"signature,omitempty"`
	PublicKey string `json:"public_key,omitempty"`
	ExpiresAt int64  `json:"expires_at,omitempty"`
	Data      string `json:"data,omitempty"`
}

func endpointValid(raw string) bool {
	u, err := url.Parse(raw)
	return err == nil && u.Scheme == "wss" && u.Hostname() != "" && u.User == nil && u.RawQuery == "" && u.Fragment == ""
}

func loopbackTarget(raw string) bool {
	host, port, err := net.SplitHostPort(raw)
	if err != nil || port == "" {
		return false
	}
	ip := net.ParseIP(host)
	return ip != nil && ip.IsLoopback()
}

func (t *Tunnel) validate() error {
	if !endpointValid(t.Endpoint) || t.AgentID == "" || t.Token == "" {
		return errors.New("PAM tunnel configuration invalid")
	}
	if len(t.Targets) == 0 {
		return errors.New("PAM local targets required")
	}
	for protocol, target := range t.Targets {
		if (protocol != "SSH" && protocol != "RDP") || !loopbackTarget(target) {
			return errors.New("PAM target must be SSH/RDP on a loopback IP")
		}
	}
	return nil
}

// Run reconnects to the gateway. The connection carries no host traffic until
// a fresh, authenticated start frame is received.
func (t *Tunnel) Run(ctx context.Context, report func(error)) error {
	if err := t.validate(); err != nil {
		return err
	}
	if report == nil {
		report = func(error) {}
	}
	backoff := time.Second
	for ctx.Err() == nil {
		dialer := websocket.Dialer{HandshakeTimeout: 5 * time.Second, TLSClientConfig: &tls.Config{MinVersion: tls.VersionTLS13}}
		header := http.Header{"Authorization": {"Bearer " + t.Token}, "X-Agent-ID": {t.AgentID}}
		conn, _, err := dialer.DialContext(ctx, t.Endpoint, header)
		if err == nil {
			backoff = time.Second
			err = t.serve(ctx, conn)
			_ = conn.Close()
		}
		if ctx.Err() != nil {
			break
		}
		report(fmt.Errorf("PAM tunnel disconnected: %w", err))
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

func (t *Tunnel) verifyStart(f frame) error {
	if f.Type != "start" || len(f.Session) == 0 || len(f.Session) > 128 || strings.ContainsAny(f.Session, "\r\n") || t.Targets[f.Protocol] == "" {
		return errors.New("invalid PAM session")
	}
	nonce, err := hex.DecodeString(f.Nonce)
	if err != nil || len(nonce) != 16 || f.Nonce != hex.EncodeToString(nonce) {
		return errors.New("invalid PAM nonce")
	}
	challenge, err := base64.StdEncoding.DecodeString(f.Challenge)
	if err != nil || len(challenge) != 32 {
		return errors.New("invalid PAM challenge")
	}
	now := time.Now()
	if f.IssuedAt < now.Add(-30*time.Second).Unix() || f.IssuedAt > now.Add(30*time.Second).Unix() {
		return errors.New("expired PAM start")
	}
	sig, err := base64.StdEncoding.DecodeString(f.Signature)
	if err != nil {
		return errors.New("invalid PAM signature")
	}
	mac := hmac.New(sha256.New, []byte(t.Token))
	_, _ = fmt.Fprintf(mac, "%s\n%s\n%s\n%s\n%s\n%d", t.AgentID, f.Session, f.Protocol, f.Nonce, f.Challenge, f.IssuedAt)
	if !hmac.Equal(mac.Sum(nil), sig) {
		return errors.New("PAM signature mismatch")
	}
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.seen == nil {
		t.seen = make(map[string]time.Time)
	}
	for key, expiry := range t.seen {
		if now.After(expiry) {
			delete(t.seen, key)
		}
	}
	if _, found := t.seen[f.Nonce]; found {
		return errors.New("PAM start replay")
	}
	t.seen[f.Nonce] = now.Add(sessionLifetime)
	return nil
}

// sshPublicKey encodes the Ed25519 public key in SSH wire format.
func sshPublicKey(pub ed25519.PublicKey) string {
	appendField := func(out []byte, value []byte) []byte {
		var size [4]byte
		binary.BigEndian.PutUint32(size[:], uint32(len(value)))
		out = append(out, size[:]...)
		return append(out, value...)
	}
	blob := appendField(nil, []byte("ssh-ed25519"))
	blob = appendField(blob, pub)
	return "ssh-ed25519 " + base64.StdEncoding.EncodeToString(blob)
}

func (t *Tunnel) serve(ctx context.Context, ws *websocket.Conn) error {
	ws.SetReadLimit(64 << 10)
	_ = ws.SetReadDeadline(time.Now().Add(60 * time.Second))
	var start frame
	if err := ws.ReadJSON(&start); err != nil {
		return err
	}
	if err := t.verifyStart(start); err != nil {
		return err
	}
	pub, private, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		return err
	}
	defer clear(private)
	challenge, _ := base64.StdEncoding.DecodeString(start.Challenge)
	expires := time.Now().Add(sessionLifetime)
	proof := fmt.Sprintf("%s\n%s\n%d\n%s", t.AgentID, start.Session, expires.Unix(), start.Challenge)
	ready := frame{Type: "ready", Session: start.Session, PublicKey: sshPublicKey(pub), ExpiresAt: expires.Unix(),
		Signature: base64.StdEncoding.EncodeToString(ed25519.Sign(private, append(challenge, []byte(proof)...)))}
	_ = ws.SetWriteDeadline(time.Now().Add(5 * time.Second))
	if err := ws.WriteJSON(ready); err != nil {
		return err
	}
	// The private key is only used for the proof and is erased before forwarding.
	clear(private)
	sessionCtx, cancel := context.WithDeadline(ctx, expires)
	defer cancel()
	tcp, err := (&net.Dialer{Timeout: 5 * time.Second}).DialContext(sessionCtx, "tcp", t.Targets[start.Protocol])
	if err != nil {
		return err
	}
	defer tcp.Close()
	_ = tcp.SetDeadline(expires)
	_ = ws.SetReadDeadline(expires)
	done := make(chan error, 2)
	go func() {
		var total int64
		for {
			var f frame
			if err := ws.ReadJSON(&f); err != nil {
				done <- err
				return
			}
			if f.Type == "close" {
				done <- nil
				return
			}
			if f.Type != "data" || f.Session != start.Session {
				done <- errors.New("invalid PAM frame")
				return
			}
			data, err := base64.StdEncoding.DecodeString(f.Data)
			if err != nil || len(data) > 32<<10 || total+int64(len(data)) > 64<<20 {
				done <- errors.New("PAM input limit exceeded")
				return
			}
			total += int64(len(data))
			if _, err := tcp.Write(data); err != nil {
				done <- err
				return
			}
		}
	}()
	go func() {
		buf := make([]byte, 16<<10)
		var total int64
		for {
			n, err := tcp.Read(buf)
			if n > 0 {
				total += int64(n)
				if total > 64<<20 {
					done <- errors.New("PAM output limit exceeded")
					return
				}
				_ = ws.SetWriteDeadline(time.Now().Add(5 * time.Second))
				if writeErr := ws.WriteJSON(frame{Type: "data", Session: start.Session, Data: base64.StdEncoding.EncodeToString(buf[:n])}); writeErr != nil {
					done <- writeErr
					return
				}
			}
			if err != nil {
				done <- err
				return
			}
		}
	}()
	select {
	case err := <-done:
		return err
	case <-sessionCtx.Done():
		return sessionCtx.Err()
	}
}

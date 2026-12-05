package pam

import (
	"crypto/ed25519"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"fmt"
	"strings"
	"testing"
	"time"
)

func signedStart(t *Tunnel) frame {
	nonce := make([]byte, 16)
	challenge := make([]byte, 32)
	_, _ = rand.Read(nonce)
	_, _ = rand.Read(challenge)
	f := frame{Type: "start", Session: "session-1", Protocol: "SSH", Nonce: hex.EncodeToString(nonce),
		Challenge: base64.StdEncoding.EncodeToString(challenge), IssuedAt: time.Now().Unix()}
	mac := hmac.New(sha256.New, []byte(t.Token))
	_, _ = fmt.Fprintf(mac, "%s\n%s\n%s\n%s\n%s\n%d", t.AgentID, f.Session, f.Protocol, f.Nonce, f.Challenge, f.IssuedAt)
	f.Signature = base64.StdEncoding.EncodeToString(mac.Sum(nil))
	return f
}

func TestStartAuthorizationAndReplay(t *testing.T) {
	tunnel := &Tunnel{AgentID: "agent-1", Token: "test-token", Targets: map[string]string{"SSH": "127.0.0.1:22"}}
	f := signedStart(tunnel)
	bad := f
	bad.Protocol = "RDP"
	if tunnel.verifyStart(bad) == nil {
		t.Fatal("unapproved protocol accepted")
	}
	bad = f
	bad.Session = "other"
	if tunnel.verifyStart(bad) == nil {
		t.Fatal("altered session accepted")
	}
	bad = f
	bad.IssuedAt -= 120
	if tunnel.verifyStart(bad) == nil {
		t.Fatal("stale start accepted")
	}
	if err := tunnel.verifyStart(f); err != nil {
		t.Fatal(err)
	}
	if tunnel.verifyStart(f) == nil {
		t.Fatal("replay accepted")
	}
}

func TestConfigurationAndEd25519Key(t *testing.T) {
	tunnel := &Tunnel{Endpoint: "wss://gateway.example/pam", AgentID: "agent", Token: "token", Targets: map[string]string{"SSH": "127.0.0.1:22"}}
	if err := tunnel.validate(); err != nil {
		t.Fatal(err)
	}
	tunnel.Targets["RDP"] = "192.0.2.1:3389"
	if tunnel.validate() == nil {
		t.Fatal("remote target accepted")
	}
	delete(tunnel.Targets, "RDP")
	tunnel.Endpoint = "ws://gateway.example/pam"
	if tunnel.validate() == nil {
		t.Fatal("plaintext endpoint accepted")
	}
	pub, private, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasPrefix(sshPublicKey(pub), "ssh-ed25519 ") {
		t.Fatal("SSH key format missing")
	}
	message := []byte("challenge")
	if !ed25519.Verify(pub, message, ed25519.Sign(private, message)) {
		t.Fatal("key proof invalid")
	}
}

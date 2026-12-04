package terminal

import (
	"crypto/hmac"
	"crypto/sha256"
	"encoding/base64"
	"fmt"
	"testing"
	"time"
)

func TestDangerousCommandsDenied(t *testing.T) {
	for _, input := range []string{
		"rm -rf /", "mkfs.ext4", "cmd.exe", "powershell", "sh", "bash", "disk;rm", "../date", "", "RM", "date\nrm -rf /",
	} {
		if _, _, err := approvedCommand(input); err == nil {
			t.Errorf("unsafe profile accepted: %q", input)
		}
	}
}

func TestEndpointRequiresAuthenticatedTransport(t *testing.T) {
	for _, endpoint := range []string{"ws://localhost/terminal", "wss://user:pass@example.com/terminal", "wss://example.com/terminal?token=x", "https://example.com/terminal"} {
		if err := validateEndpoint(endpoint); err == nil {
			t.Errorf("insecure endpoint accepted: %q", endpoint)
		}
	}
	if err := validateEndpoint("wss://example.com/terminal"); err != nil {
		t.Fatal(err)
	}
}

func TestSignedStartRejectsReplayAndTampering(t *testing.T) {
	r := &Relay{AgentID: "node-1", Token: "test-only-key"}
	f := frame{Type: "start", Profile: "date", Nonce: "00112233445566778899aabbccddeeff", IssuedAt: time.Now().Unix()}
	mac := hmac.New(sha256.New, []byte(r.Token))
	_, _ = fmt.Fprintf(mac, "%s\n%s\n%s\n%d", r.AgentID, f.Profile, f.Nonce, f.IssuedAt)
	f.Signature = base64.StdEncoding.EncodeToString(mac.Sum(nil))
	tampered := f
	tampered.Profile = "echo"
	if err := r.verifyStart(tampered); err == nil {
		t.Fatal("tampered profile accepted")
	}
	if err := r.verifyStart(f); err != nil {
		t.Fatal(err)
	}
	if err := r.verifyStart(f); err == nil {
		t.Fatal("replayed start accepted")
	}
}

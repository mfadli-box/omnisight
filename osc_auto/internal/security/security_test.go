package security

import (
	"strings"
	"testing"
	"time"
)

func TestSignatureAndFreshness(t *testing.T) {
	key := []byte(strings.Repeat("k", 32))
	now := time.Unix(1700000000, 0)
	timestamp := "1700000000"
	nonce := strings.Repeat("ab", 32)
	body := []byte(`{"metric":1}`)
	signature := Signature(key, "agent-1", "POST", "/telemetry", timestamp, nonce, body)
	if !Verify(key, "agent-1", "POST", "/telemetry", timestamp, nonce, signature, body, now) {
		t.Fatal("valid signature rejected")
	}
	for _, test := range []struct {
		agent, nonce, signature string
		body                    []byte
		now                     time.Time
	}{
		{"agent-2", nonce, signature, body, now},
		{"agent-1", strings.Repeat("bc", 32), signature, body, now},
		{"agent-1", nonce, "", body, now},
		{"agent-1", nonce, signature, []byte("tampered"), now},
		{"agent-1", nonce, signature, body, now.Add(301 * time.Second)},
	} {
		if Verify(key, test.agent, "POST", "/telemetry", timestamp, test.nonce, test.signature, test.body, test.now) {
			t.Fatal("invalid request accepted")
		}
	}
}

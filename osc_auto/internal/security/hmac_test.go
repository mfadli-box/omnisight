package security

import (
	"crypto/hmac"
	"testing"
)

func TestGenerateSignatureAndTampering(t *testing.T) {
	key := "0123456789abcdef0123456789abcdef"
	agent := []byte("agent-1")
	timestamp := []byte("1700000000")
	nonce := []byte("550e8400-e29b-41d4-a716-446655440000")
	signature, err := GenerateSignature(agent, timestamp, nonce, []byte(`{"temperature":21}`), key)
	if err != nil {
		t.Fatal(err)
	}
	const expected = "45731342dd94896329842cce060d5f85758ec87988607665888a11f21fa4aae4"
	if signature != expected {
		t.Fatalf("unexpected signature %s", signature)
	}
	again, err := GenerateSignature(agent, timestamp, nonce, []byte(`{"temperature":21}`), key)
	if err != nil || again != signature {
		t.Fatal("signature is not deterministic")
	}
	modified, err := GenerateSignature(agent, timestamp, nonce, []byte(`{"temperature":22}`), key)
	if err != nil || hmac.Equal([]byte(signature), []byte(modified)) {
		t.Fatal("payload modification not detected")
	}
}

func TestUUIDNonce(t *testing.T) {
	first, err := UUIDNonce()
	if err != nil || !validUUIDv4(first) {
		t.Fatalf("invalid UUID nonce: %v", err)
	}
	second, err := UUIDNonce()
	if err != nil || !validUUIDv4(second) || first == second {
		t.Fatal("nonce is invalid or repeated")
	}
	if _, err := GenerateSignature([]byte("agent"), []byte("1700000000"), []byte("invalid"), nil, "0123456789abcdef0123456789abcdef"); err == nil {
		t.Fatal("invalid nonce accepted")
	}
}

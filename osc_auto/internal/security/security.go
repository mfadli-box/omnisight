package security

import (
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"os"
	"strconv"
	"strings"
	"time"
)

func ReadKey(path string) ([]byte, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	key := []byte(strings.TrimSpace(string(data)))
	if len(key) < 32 || len(key) > 4096 {
		return nil, errors.New("HMAC key must be 32 to 4096 bytes")
	}
	return key, nil
}

func Nonce() (string, error) {
	var raw [32]byte
	if _, err := rand.Read(raw[:]); err != nil {
		return "", err
	}
	return hex.EncodeToString(raw[:]), nil
}

// Canonical input: version, agent ID, method, escaped request URI, Unix timestamp,
// hex nonce, SHA-256 body digest, separated by newlines.
func Signature(key []byte, agent, method, uri, timestamp, nonce string, body []byte) string {
	digest := sha256.Sum256(body)
	mac := hmac.New(sha256.New, key)
	_, _ = fmt.Fprintf(mac, "v1\n%s\n%s\n%s\n%s\n%s\n%x", agent, method, uri, timestamp, nonce, digest)
	return hex.EncodeToString(mac.Sum(nil))
}

// Verify checks request integrity and freshness. The receiver must atomically
// reserve the nonce per agent in shared durable storage before accepting data.
func Verify(key []byte, agent, method, uri, timestamp, nonce, signature string, body []byte, now time.Time) bool {
	if len(key) < 32 || len(nonce) != 64 || len(signature) != 64 || strings.ContainsAny(agent, "\r\n") {
		return false
	}
	rawNonce, err := hex.DecodeString(nonce)
	if err != nil || len(rawNonce) != 32 {
		return false
	}
	signed, err := hex.DecodeString(signature)
	if err != nil {
		return false
	}
	seconds, err := strconv.ParseInt(timestamp, 10, 64)
	if err != nil || strconv.FormatInt(seconds, 10) != timestamp {
		return false
	}
	diff := now.Unix() - seconds
	if diff < -300 || diff > 300 {
		return false
	}
	expected, _ := hex.DecodeString(Signature(key, agent, method, uri, timestamp, nonce, body))
	return hmac.Equal(signed, expected)
}

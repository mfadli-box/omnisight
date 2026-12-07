package security

import (
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"strconv"
	"strings"
)

// GenerateSignature signs the agent, Unix timestamp, UUID nonce and payload hash.
func GenerateSignature(agentID, timestamp, nonce, payloadBytes []byte, secretKey string) (string, error) {
	if len(secretKey) < 32 || len(secretKey) > 4096 || len(agentID) == 0 || len(agentID) > 128 || strings.ContainsAny(string(agentID), ":\r\n") {
		return "", errors.New("invalid signing parameters")
	}
	seconds, err := strconv.ParseInt(string(timestamp), 10, 64)
	if err != nil || strconv.FormatInt(seconds, 10) != string(timestamp) {
		return "", errors.New("invalid timestamp")
	}
	if !validUUIDv4(string(nonce)) {
		return "", errors.New("invalid nonce")
	}
	digest := sha256.Sum256(payloadBytes)
	mac := hmac.New(sha256.New, []byte(secretKey))
	_, _ = fmt.Fprintf(mac, "%s:%s:%s:%x", agentID, timestamp, nonce, digest)
	return hex.EncodeToString(mac.Sum(nil)), nil
}

func validUUIDv4(value string) bool {
	if len(value) != 36 || value[8] != '-' || value[13] != '-' || value[18] != '-' || value[23] != '-' || value[14] != '4' || !strings.ContainsRune("89ab", rune(value[19])) {
		return false
	}
	for i, c := range value {
		if i == 8 || i == 13 || i == 18 || i == 23 {
			continue
		}
		if !(c >= '0' && c <= '9' || c >= 'a' && c <= 'f') {
			return false
		}
	}
	return true
}

func UUIDNonce() (string, error) {
	var value [16]byte
	if _, err := rand.Read(value[:]); err != nil {
		return "", err
	}
	value[6] = (value[6] & 0x0f) | 0x40
	value[8] = (value[8] & 0x3f) | 0x80
	return fmt.Sprintf("%x-%x-%x-%x-%x", value[0:4], value[4:6], value[6:8], value[8:10], value[10:16]), nil
}

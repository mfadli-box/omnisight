package transport

import (
	"crypto/aes"
	"crypto/cipher"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"io"
	"log/slog"
	"os"
	"path/filepath"
	"time"
)

const (
	maxSamples  = 32
	maxBody     = 128 * 1024
	maxAge      = 5 * time.Minute
	maxSnapshot = 6 << 20 // 32 encrypted reports plus JSON/base64 overhead.
	bufferName  = "telemetry-v1.queue"
)

// EnableBuffer must be called before the first delivery. Use a private directory
// owned by one service instance. Key rotation invalidates the previous backlog.
func (c *Client) EnableBuffer(dir string) error {
	if !filepath.IsAbs(dir) || len(c.Key) < 32 || c.AgentID == "" {
		return errors.New("invalid telemetry buffer configuration")
	}
	if err := os.MkdirAll(dir, 0700); err != nil {
		return err
	}
	mac := hmac.New(sha256.New, c.Key)
	mac.Write([]byte("omnisight.telemetry.buffer.v1\x00" + c.AgentID))
	key := mac.Sum(nil)
	block, err := aes.NewCipher(key)
	clear(key)
	if err != nil {
		return err
	}
	aead, err := cipher.NewGCMWithRandomNonce(block)
	if err != nil {
		return err
	}
	b := backlog{AEAD: aead, path: filepath.Join(dir, bufferName)}
	if err := b.restore(c.AgentID); err != nil {
		return err
	}
	c.pending = b
	return nil
}

func (b *backlog) restore(agent string) error {
	f, err := os.Open(b.path)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	data, err := io.ReadAll(io.LimitReader(f, maxSnapshot+1))
	f.Close()
	if err != nil {
		return err
	}
	var records [][]byte
	if len(data) > maxSnapshot || json.Unmarshal(data, &records) != nil || len(records) > maxSamples {
		slog.Warn("invalid telemetry snapshot discarded")
		return b.save()
	}
	now := time.Now()
	for _, sealed := range records {
		if len(sealed) > maxBody+b.Overhead() {
			continue
		}
		raw, err := b.Open(nil, nil, sealed, nil)
		var r report
		if err != nil || json.Unmarshal(raw, &r) != nil || r.AgentID != agent || r.SampleID == "" ||
			r.CollectedAt.After(now) || !r.CollectedAt.Add(maxAge).After(now) {
			continue
		}
		b.items = append(b.items, entry{sealed, r.CollectedAt.Add(maxAge)})
	}
	if len(b.items) != len(records) {
		slog.Warn("expired or unreadable telemetry records discarded", "count", len(records)-len(b.items))
		return b.save()
	}
	return nil
}

func (b *backlog) save() error {
	if b.path == "" {
		return nil
	}
	if len(b.items) == 0 {
		err := os.Remove(b.path)
		if errors.Is(err, os.ErrNotExist) {
			return nil
		}
		return err
	}
	records := make([][]byte, len(b.items))
	for i, item := range b.items {
		records[i] = item.data
	}
	temp := b.path + ".tmp"
	if err := os.Remove(temp); err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	file, err := os.OpenFile(temp, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if err != nil {
		return err
	}
	defer os.Remove(temp)
	err = json.NewEncoder(file).Encode(records)
	if err == nil {
		err = file.Sync()
	}
	if err = errors.Join(err, file.Close()); err != nil {
		return err
	}
	return os.Rename(temp, b.path)
}

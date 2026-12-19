package transport

import (
	"crypto/aes"
	"crypto/cipher"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"
)

const (
	maxSamples  = 86400
	maxBytes    = 32 << 20
	pageSamples = 128
	pageBytes   = 1 << 20
	maxBody     = 128 * 1024
	maxAge      = 24 * time.Hour
	maxSnapshot = 6 << 20 // Legacy snapshot read limit.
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

// Account for Base64, quotes, commas, brackets and newline conservatively.
func (e entry) cost() int { return base64.StdEncoding.EncodedLen(len(e.data)) + 6 }

func (b *backlog) mark(part int) {
	if b.path == "" {
		return
	}
	if b.dirty == nil {
		b.dirty = make(map[int]bool)
	}
	b.dirty[part] = true
}

func (b *backlog) dropFirst() {
	b.mark(b.items[0].part)
	b.used -= b.items[0].cost()
	b.items[0] = entry{}
	b.items = b.items[1:]
}

func (b *backlog) expire(now time.Time) {
	for len(b.items) > 0 && !b.items[0].expires.After(now) {
		b.dropFirst()
	}
}

func (b *backlog) appendItem(item entry) {
	b.items = append(b.items, item)
	b.used += item.cost()
	b.mark(item.part)
	for len(b.items) > maxSamples || b.used > maxBytes {
		b.dropFirst()
	}
}

func (b *backlog) filename(part int) string {
	if part == 0 {
		return b.path
	}
	return fmt.Sprintf("%s.%010d", b.path, part)
}

func (b *backlog) restore(agent string) error {
	files, err := os.ReadDir(filepath.Dir(b.path))
	if err != nil {
		return err
	}
	now := time.Now()
	for _, f := range files {
		name := f.Name()
		clean := strings.TrimSuffix(name, ".tmp")
		part := 0
		if clean != bufferName {
			suffix, ok := strings.CutPrefix(clean, bufferName+".")
			if !ok || len(suffix) != 10 {
				continue
			}
			part, err = strconv.Atoi(suffix)
			if err != nil || part <= 0 || filepath.Base(b.filename(part)) != clean {
				continue
			}
		}
		if !f.Type().IsRegular() {
			return errors.New("invalid telemetry queue file")
		}
		if name != clean {
			if err := os.Remove(b.filename(part) + ".tmp"); err != nil {
				return err
			}
			continue
		}
		if err := b.restorePage(agent, part, now); err != nil {
			return err
		}
	}
	return b.save()
}

func (b *backlog) restorePage(agent string, part int, now time.Time) error {
	f, err := os.Open(b.filename(part))
	if err != nil {
		return err
	}
	data, err := io.ReadAll(io.LimitReader(f, maxSnapshot+1))
	f.Close()
	if err != nil {
		return err
	}
	var records [][]byte
	if len(data) > maxSnapshot || json.Unmarshal(data, &records) != nil || len(records) > pageSamples {
		slog.Warn("invalid telemetry snapshot discarded")
		b.mark(part)
		return nil
	}
	kept := 0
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
		b.appendItem(entry{sealed, r.CollectedAt.Add(maxAge), part})
		kept++
	}
	if kept == len(records) && kept > 0 {
		delete(b.dirty, part)
	} else {
		b.mark(part)
	}
	return nil
}

// Only rewrite changed pages. Process evictions first to bound temporary disk use.
func (b *backlog) save() error {
	if b.path == "" {
		return nil
	}
	parts := make([]int, 0, len(b.dirty))
	for part := range b.dirty {
		parts = append(parts, part)
	}
	sort.Ints(parts)
	for _, part := range parts {
		start := sort.Search(len(b.items), func(i int) bool { return b.items[i].part >= part })
		var records [][]byte
		for i := start; i < len(b.items) && b.items[i].part == part; i++ {
			records = append(records, b.items[i].data)
		}
		if err := savePage(b.filename(part), records); err != nil {
			return err
		}
		delete(b.dirty, part)
	}
	return nil
}

func savePage(path string, records [][]byte) error {
	if len(records) == 0 {
		err := os.Remove(path)
		if errors.Is(err, os.ErrNotExist) {
			return nil
		}
		return err
	}
	temp := path + ".tmp"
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
	return os.Rename(temp, path)
}

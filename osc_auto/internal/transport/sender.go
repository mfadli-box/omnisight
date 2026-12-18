package transport

import (
	"context"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"encoding/json"
	"errors"
	"log/slog"
	"net/url"
	"time"

	"omnisight/osc_auto/internal/collector"
	"omnisight/osc_auto/internal/security"
)

var errThrottled = errors.New("telemetry endpoint returned HTTP 429")

type report struct {
	collector.SystemMetricsPayload
	SampleID       string `json:"sample_id"`
	ActiveEndpoint string `json:"active_endpoint,omitempty"`
	EndpointRole   string `json:"endpoint_role,omitempty"`
	Buffered       bool   `json:"buffered,omitempty"`
}

type entry struct {
	data    []byte
	expires time.Time
}
type backlog struct {
	cipher.AEAD
	items []entry
	path  string
}

func (b *backlog) push(body []byte) error {
	if len(body) > maxBody {
		return errors.New("sample exceeds buffer limit")
	}
	if b.AEAD == nil {
		var key [32]byte
		rand.Read(key[:])
		block, err := aes.NewCipher(key[:])
		clear(key[:])
		if err != nil {
			return err
		}
		b.AEAD, err = cipher.NewGCMWithRandomNonce(block)
		if err != nil {
			return err
		}
	}
	now := time.Now()
	for len(b.items) > 0 && !b.items[0].expires.After(now) {
		b.items = b.items[1:]
	}
	if len(b.items) >= maxSamples {
		b.items = b.items[1:]
		slog.Warn("telemetry queue full, oldest sample dropped")
	}
	b.items = append(b.items, entry{b.Seal(nil, nil, body, nil), now.Add(maxAge)})
	return b.save()
}

func (c *Client) deliver(ctx context.Context, endpoint *url.URL, r report) (bool, error) {
	r.ActiveEndpoint = "https://" + endpoint.Host
	r.EndpointRole = "primary"
	if endpoint == c.secondary {
		r.EndpointRole = "secondary"
	}
	body, err := json.Marshal(r)
	if err != nil {
		return false, err
	}
	return c.post(ctx, endpoint, body, nil)
}

// SendTelemetry serializes collection cycles. Each attempt signs the actual destination and a new nonce.
func (c *Client) SendTelemetry(ctx context.Context, payload collector.SystemMetricsPayload) error {
	c.delivery.Lock()
	defer c.delivery.Unlock()
	if payload.AgentID == "" {
		payload.AgentID = c.AgentID
	}
	if payload.AgentID != c.AgentID {
		return errors.New("payload agent ID does not match client")
	}
	id, err := security.UUIDNonce()
	if err != nil {
		return err
	}
	if payload.CollectedAt.IsZero() {
		payload.CollectedAt = time.Now().UTC()
	}
	r := report{SystemMetricsPayload: payload, SampleID: id}
	endpoint := c.Endpoint
	for attempt := 0; attempt < 4; attempt++ {
		retry, sendErr := c.deliver(ctx, endpoint, r)
		if sendErr == nil {
			c.flush(ctx, endpoint)
			return nil
		}
		if !retry {
			return sendErr
		}
		if attempt == 3 || ctx.Err() != nil || endpoint == c.secondary {
			return c.queue(r, sendErr)
		}
		if c.secondary != nil && !errors.Is(sendErr, errThrottled) {
			endpoint = c.secondary
			continue
		}
		select {
		case <-time.After(time.Second << attempt):
		case <-ctx.Done():
			return c.queue(r, ctx.Err())
		}
	}
	return errors.New("telemetry attempts exhausted")
}

func (c *Client) queue(r report, cause error) error {
	body, err := json.Marshal(r)
	if err == nil {
		err = c.pending.push(body)
	}
	return errors.Join(cause, err)
}

// Keep the live report first. Old samples never replace the current dashboard state.
func (c *Client) flush(parent context.Context, endpoint *url.URL) {
	ctx, cancel := context.WithTimeout(parent, 3*time.Second)
	defer cancel()
	b := &c.pending
	before := len(b.items)
	defer func() {
		if len(b.items) != before {
			if err := b.save(); err != nil {
				slog.Warn("telemetry buffer checkpoint failed", "error", err)
			}
		}
	}()
	for sent := 0; len(b.items) > 0 && sent < 4 && ctx.Err() == nil; {
		item := b.items[0]
		if time.Now().Before(item.expires) {
			raw, err := b.Open(nil, nil, item.data, nil)
			var r report
			if err == nil && json.Unmarshal(raw, &r) == nil {
				r.Buffered = true
				retry, err := c.deliver(ctx, endpoint, r)
				if retry || ctx.Err() != nil {
					return
				}
				if err != nil {
					slog.Warn("buffered sample rejected")
				}
				sent++
			}
		}
		b.items[0] = entry{}
		b.items = b.items[1:]
	}
}

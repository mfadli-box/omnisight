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

const Version = "A3.6"

var errThrottled = errors.New("telemetry endpoint returned HTTP 429")

type agentInfo struct {
	Version    string `json:"version"`
	Mode       string `json:"mode"`
	Primary    string `json:"primary"`
	Secondary  string `json:"secondary,omitempty"`
	Deployment string `json:"deployment,omitempty"`
}

type report struct {
	AgentInfo *agentInfo `json:"agent_info,omitempty"`
	collector.SystemMetricsPayload
	SampleID       string `json:"sample_id"`
	ActiveEndpoint string `json:"active_endpoint,omitempty"`
	EndpointRole   string `json:"endpoint_role,omitempty"`
	QueueDepth     *int   `json:"queue_depth,omitempty"`
	Buffered       bool   `json:"buffered,omitempty"`
}

type entry struct {
	data    []byte
	expires time.Time
	part    int
}
type backlog struct {
	cipher.AEAD
	items []entry
	path  string
	used  int
	dirty map[int]bool
}

func (b *backlog) push(body []byte) error {
	return b.enqueue(body, time.Now())
}

func (b *backlog) enqueue(body []byte, at time.Time) error {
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
	b.expire(time.Now())
	part, count, size := 0, 0, 0
	if n := len(b.items); n > 0 {
		part = b.items[n-1].part
		for i := n - 1; i >= 0 && b.items[i].part == part; i-- {
			count++
			size += b.items[i].cost()
		}
	}
	item := entry{b.Seal(nil, nil, body, nil), at.Add(maxAge), part}
	if count >= pageSamples || size+item.cost() > pageBytes {
		item.part++
	}
	b.appendItem(item)
	return b.save()
}

func (c *Client) deliver(ctx context.Context, endpoint *url.URL, r report) (bool, error) {
	r.ActiveEndpoint = "https://" + endpoint.Host
	r.EndpointRole = "primary"
	if endpoint == c.secondary {
		r.EndpointRole = "secondary"
	}
	if !r.Buffered {
		depth := len(c.pending.items)
		r.QueueDepth = &depth
		if c.RuntimeMode != "" {
			r.AgentInfo = &agentInfo{Version: Version, Mode: c.RuntimeMode, Deployment: c.Deployment, Primary: "https://" + c.Endpoint.Host}
			if c.secondary != nil {
				r.AgentInfo.Secondary = "https://" + c.secondary.Host
			}
		}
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
	c.pending.expire(time.Now())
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
		err = c.pending.enqueue(body, r.CollectedAt)
	}
	return errors.Join(cause, err)
}

// Keep the live report first. Old samples never replace the current dashboard state.
func (c *Client) flush(parent context.Context, endpoint *url.URL) {
	ctx, cancel := context.WithTimeout(parent, 3*time.Second)
	defer cancel()
	b := &c.pending

	defer func() {
		if len(b.dirty) > 0 {
			if err := b.save(); err != nil {
				slog.Warn("telemetry buffer checkpoint failed", "error", err)
			}
		}
	}()
	for sent := 0; len(b.items) > 0 && sent < 16 && ctx.Err() == nil; {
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
		b.dropFirst()
	}
}

// ReportUninstall is called by the local installer only after service removal.
// The event uses the current deployment marker and never enters the metrics queue.
func (c *Client) ReportUninstall(ctx context.Context, deployment string) error {
	if deployment == "" {
		return errors.New("missing deployment marker")
	}
	body, err := json.Marshal(map[string]string{"agent_id": c.AgentID, "event": "uninstall", "deployment": deployment})
	if err != nil {
		return err
	}
	retry, err := c.post(ctx, c.Endpoint, body, nil)
	if retry && !errors.Is(err, errThrottled) && c.secondary != nil && ctx.Err() == nil {
		_, err = c.post(ctx, c.secondary, body, nil)
	}
	return err
}

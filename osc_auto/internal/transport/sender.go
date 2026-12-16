package transport

import (
	"context"
	"encoding/json"
	"errors"

	"omnisight/osc_auto/internal/collector"
)

// SendTelemetry signs and sends a snapshot with a fresh nonce on every attempt.
func (c *Client) SendTelemetry(ctx context.Context, payload collector.SystemMetricsPayload) error {
	if payload.AgentID == "" {
		payload.AgentID = c.AgentID
	}
	if payload.AgentID != c.AgentID {
		return errors.New("payload agent ID does not match client")
	}
	body, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	return c.Send(ctx, body)
}

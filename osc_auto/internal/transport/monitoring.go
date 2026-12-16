package transport

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/url"

	"omnisight/osc_auto/internal/telemetry"
)

func (c *Client) monitoringEndpoint(path string) *url.URL {
	return c.Endpoint.ResolveReference(&url.URL{Path: "/api/v1/monitoring/telemetry/" + path})
}

func (c *Client) MonitoringTargets(ctx context.Context, allowed []telemetry.Target) ([]telemetry.Monitor, error) {
	type targetQuery struct {
		After   string             `json:"after,omitempty"`
		Allowed []telemetry.Target `json:"allowed"`
	}
	type targetPage struct {
		Items []telemetry.Monitor `json:"items"`
		Next  string              `json:"next"`
	}
	endpoint := c.monitoringEndpoint("targets")
	query := targetQuery{Allowed: allowed}
	var monitors []telemetry.Monitor
	for ctx.Err() == nil {
		body, err := json.Marshal(query)
		if err != nil {
			return nil, err
		}
		var page targetPage
		_, err = c.post(ctx, endpoint, body, func(reader io.Reader) error {
			const limit = 512 * 1024
			payload, err := io.ReadAll(io.LimitReader(reader, limit+1))
			if err != nil {
				return err
			}
			if len(payload) > limit {
				return errors.New("monitoring target page exceeded the response limit")
			}
			return json.Unmarshal(payload, &page)
		})
		if err != nil {
			return nil, err
		}
		monitors = append(monitors, page.Items...)
		if page.Next == "" {
			return monitors, nil
		}
		if page.Next <= query.After {
			return nil, errors.New("invalid monitoring target cursor")
		}
		query.After = page.Next
	}
	return nil, ctx.Err()
}

func (c *Client) SendMonitorChecks(ctx context.Context, checks []telemetry.Check) error {
	payload := struct {
		Checks []telemetry.Check `json:"checks"`
	}{Checks: checks}
	body, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	return c.send(ctx, c.monitoringEndpoint("ingest"), body)
}

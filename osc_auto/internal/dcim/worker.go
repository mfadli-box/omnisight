package dcim

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"time"

	"omnisight/osc_auto/src/collector"
)

type Worker struct {
	Source       Source
	TelemetryURL string
	AlertURL     string
	AgentID      string
	Secret       []byte
	Client       *http.Client
	PollInterval time.Duration
	overheatSent bool
}

type telemetry struct {
	AgentID   string    `json:"agent_id"`
	Timestamp time.Time `json:"timestamp"`
	Reading
}

type alert struct {
	AgentID      string    `json:"agent_id"`
	Timestamp    time.Time `json:"timestamp"`
	Type         string    `json:"type"`
	TemperatureC float64   `json:"temperature_c"`
	ThresholdC   float64   `json:"threshold_c"`
}

func (w *Worker) Cycle(ctx context.Context) error {
	if w.Source == nil || w.AgentID == "" || len(w.Secret) == 0 || w.TelemetryURL == "" || w.AlertURL == "" {
		return errors.New("DCIM source, identity, secret, telemetry URL and alert URL are required")
	}
	reading, err := w.Source.Collect(ctx)
	if err != nil {
		return err
	}
	now := time.Now().UTC()
	// Alert first, in the same poll that observed the threshold crossing.
	if reading.CPUTemperatureC != nil && *reading.CPUTemperatureC > 85 {
		if !w.overheatSent {
			if err := postJSON(ctx, w.Client, w.AlertURL, w.AgentID, w.Secret, alert{w.AgentID, now, "CPU_OVERHEAT", *reading.CPUTemperatureC, 85}); err != nil {
				return fmt.Errorf("send overheat alert: %w", err)
			}
			w.overheatSent = true
		}
	} else if reading.CPUTemperatureC != nil {
		w.overheatSent = false
	}
	if err := postJSON(ctx, w.Client, w.TelemetryURL, w.AgentID, w.Secret, telemetry{w.AgentID, now, reading}); err != nil {
		return fmt.Errorf("send DCIM telemetry: %w", err)
	}
	return nil
}

func (w *Worker) Run(ctx context.Context, report func(error)) {
	interval := w.PollInterval
	if interval <= 0 {
		interval = 10 * time.Second
	}
	cycle := func() {
		cycleCtx, cancel := context.WithTimeout(ctx, 12*time.Second)
		defer cancel()
		if err := w.Cycle(cycleCtx); err != nil && ctx.Err() == nil && report != nil {
			report(err)
		}
	}
	cycle()
	ticker := time.NewTicker(interval)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			cycle()
		}
	}
}

func signature(body, secret []byte) string {
	return collector.Signature(body, secret)
}

package store

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"time"

	"omnisight/osc_auto/internal/config"
)

type Worker struct {
	TargetsFile string
	ReportURL   string
	AgentID     string
	Secret      []byte
	Client      *http.Client
}

type report struct {
	AgentID   string    `json:"agent_id"`
	Timestamp time.Time `json:"timestamp"`
	Results   []Result  `json:"results"`
}

func (w Worker) Cycle(ctx context.Context) error {
	if w.AgentID == "" || len(w.Secret) == 0 || w.TargetsFile == "" {
		return errors.New("store equipment worker identity and targets are required")
	}
	u, err := url.Parse(w.ReportURL)
	if err != nil || u.Host == "" || !config.SecureAgentURL(u) || u.User != nil || u.RawQuery != "" || u.Fragment != "" {
		return errors.New("store equipment report URL must use HTTPS or loopback HTTP without query")
	}
	targets, err := LoadTargets(w.TargetsFile)
	if err != nil {
		return err
	}
	if len(targets) == 0 {
		return nil
	}
	results := CheckAll(ctx, targets)
	if err := ctx.Err(); err != nil {
		return err
	}
	body, err := json.Marshal(report{AgentID: w.AgentID, Timestamp: time.Now().UTC(), Results: results})
	if err != nil {
		return errors.New("encode store equipment report failed")
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, w.ReportURL, bytes.NewReader(body))
	if err != nil {
		return errors.New("prepare store equipment report failed")
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Agent-ID", w.AgentID)
	mac := hmac.New(sha256.New, w.Secret)
	_, _ = mac.Write(body)
	req.Header.Set("X-Agent-Signature", hex.EncodeToString(mac.Sum(nil)))
	client := w.Client
	if client == nil {
		client = &http.Client{}
	}
	bounded := *client
	if bounded.Timeout == 0 || bounded.Timeout > 5*time.Second {
		bounded.Timeout = 5 * time.Second
	}
	bounded.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	resp, err := bounded.Do(req)
	if err != nil {
		return errors.New("send store equipment report failed")
	}
	defer resp.Body.Close()
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 1024))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("store equipment report rejected: HTTP %d", resp.StatusCode)
	}
	return nil
}

func (w Worker) Run(ctx context.Context, onError func(error)) {
	cycle := func() {
		cycleCtx, cancel := context.WithTimeout(ctx, 9*time.Second)
		defer cancel()
		if err := w.Cycle(cycleCtx); err != nil && ctx.Err() == nil && onError != nil {
			onError(err)
		}
	}
	cycle()
	ticker := time.NewTicker(10 * time.Second)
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

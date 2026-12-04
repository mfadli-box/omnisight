package probe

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
	"os"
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
	if w.AgentID == "" || len(w.Secret) == 0 {
		return errors.New("agent identity is required")
	}
	u, err := url.Parse(w.ReportURL)
	if err != nil || u.Host == "" || !config.SecureAgentURL(u) || u.User != nil || u.RawQuery != "" || u.Fragment != "" {
		return errors.New("probe report URL must use HTTPS or Docker loopback without query")
	}
	file, err := os.Open(w.TargetsFile)
	if err != nil {
		return fmt.Errorf("open probe targets: %w", err)
	}
	defer file.Close()
	var targets []Target
	decoder := json.NewDecoder(io.LimitReader(file, 1<<20))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&targets); err != nil {
		return fmt.Errorf("decode probe targets: %w", err)
	}
	var trailing any
	if decoder.Decode(&trailing) != io.EOF {
		return errors.New("probe targets contain trailing data")
	}
	if len(targets) > 1000 {
		return errors.New("probe target limit exceeded")
	}
	for _, target := range targets {
		if _, _, _, err := parseTarget(target); err != nil {
			return fmt.Errorf("invalid probe target: %w", err)
		}
	}
	if len(targets) == 0 {
		return nil
	}
	results := CheckAll(ctx, targets)
	body, err := json.Marshal(report{AgentID: w.AgentID, Timestamp: time.Now().UTC(), Results: results})
	if err != nil {
		return fmt.Errorf("encode probe report: %w", err)
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, w.ReportURL, bytes.NewReader(body))
	if err != nil {
		return fmt.Errorf("prepare probe report: %w", err)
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
	if bounded.Timeout == 0 || bounded.Timeout > 10*time.Second {
		bounded.Timeout = 10 * time.Second
	}
	bounded.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	resp, err := bounded.Do(req)
	if err != nil {
		return fmt.Errorf("send probe report: %w", err)
	}
	defer resp.Body.Close()
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("probe report rejected: HTTP %d", resp.StatusCode)
	}
	return nil
}

func (w Worker) Run(ctx context.Context, onError func(error)) {
	cycle := func() {
		cycleCtx, cancel := context.WithTimeout(ctx, 25*time.Second)
		defer cancel()
		if err := w.Cycle(cycleCtx); err != nil && ctx.Err() == nil && onError != nil {
			onError(err)
		}
	}
	cycle()
	ticker := time.NewTicker(30 * time.Second)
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

package nginx

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"omnisight/osc_auto/internal/config"
)

type Job struct {
	ID      string `json:"id"`
	Name    string `json:"name"`
	Content string `json:"content"`
}

type result struct {
	JobID   string `json:"job_id"`
	AgentID string `json:"agent_id"`
	Status  string `json:"status"`
	Stderr  string `json:"stderr,omitempty"`
}

type Worker struct {
	JobsURL   string
	ReportURL string
	AgentID   string
	Token     string
	Client    *http.Client
	Syncer    *Syncer
}

func validURL(raw string) bool {
	u, err := url.Parse(raw)
	return err == nil && u.Host != "" && config.SecureAgentURL(u) && u.User == nil &&
		u.RawQuery == "" && u.Fragment == "" && strings.HasPrefix(u.Path, "/api/v1/agent/nginx/")
}

func (w *Worker) Cycle(ctx context.Context) error {
	if !validURL(w.JobsURL) || !validURL(w.ReportURL) || w.AgentID == "" ||
		w.Token == "" || strings.ContainsAny(w.Token, "\r\n") || w.Syncer == nil {
		return errors.New("nginx worker configuration is invalid")
	}
	client := w.Client
	if client == nil {
		client = &http.Client{}
	}
	bounded := *client
	if bounded.Timeout == 0 || bounded.Timeout > 15*time.Second {
		bounded.Timeout = 15 * time.Second
	}
	bounded.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, w.JobsURL, nil)
	if err != nil {
		return err
	}
	req.Header.Set("Authorization", "Bearer "+w.Token)
	req.Header.Set("X-Agent-ID", w.AgentID)
	resp, err := bounded.Do(req)
	if err != nil {
		return errors.New("nginx job request failed")
	}
	defer resp.Body.Close()
	if resp.StatusCode == http.StatusNoContent {
		return nil
	}
	if resp.StatusCode != http.StatusOK {
		return fmt.Errorf("nginx job request rejected: HTTP %d", resp.StatusCode)
	}
	var job Job
	decoder := json.NewDecoder(io.LimitReader(resp.Body, 1<<20+4096))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&job); err != nil {
		return errors.New("invalid nginx job response")
	}
	var trailing any
	if decoder.Decode(&trailing) != io.EOF || job.ID == "" || len(job.ID) > 128 {
		return errors.New("invalid nginx job response")
	}
	applyErr := w.Syncer.Sync(ctx, job.Name, []byte(job.Content))
	report := result{JobID: job.ID, AgentID: w.AgentID, Status: "applied"}
	if applyErr != nil {
		report.Status = "failed"
		report.Stderr = applyErr.Error()
		if len(report.Stderr) > 16*1024 {
			report.Stderr = report.Stderr[:16*1024]
		}
	}
	body, err := json.Marshal(report)
	if err != nil {
		return err
	}
	req, err = http.NewRequestWithContext(ctx, http.MethodPost, w.ReportURL, bytes.NewReader(body))
	if err != nil {
		return err
	}
	req.Header.Set("Authorization", "Bearer "+w.Token)
	req.Header.Set("X-Agent-ID", w.AgentID)
	req.Header.Set("Content-Type", "application/json")
	resp, err = bounded.Do(req)
	if err != nil {
		return errors.New("nginx result report failed")
	}
	defer resp.Body.Close()
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("nginx result report rejected: HTTP %d", resp.StatusCode)
	}
	return nil
}

func (w *Worker) Run(ctx context.Context, onError func(error)) {
	cycle := func() {
		cycleCtx, cancel := context.WithTimeout(ctx, 30*time.Second)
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

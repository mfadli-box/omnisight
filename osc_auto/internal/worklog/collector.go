package worklog

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"time"
)

const maxNoteSize = 512 * 1024

var filenamePattern = regexp.MustCompile(`^[0-9]{8}-[0-9]{3}\.md$`)

// Collector registers local work logs with the backend. A successful response
// acknowledges one checksum; changed files are sent again on the next scan.
type Collector struct {
	Directory string
	Endpoint  string
	AgentID   string
	Token     string
	Client    *http.Client
	seen      map[string]string
}

type Report struct {
	AgentID        string `json:"agent_id"`
	DocPath        string `json:"doc_path"`
	Filename       string `json:"filename"`
	ChecksumSHA256 string `json:"checksum_sha256"`
	SizeBytes      int    `json:"size_bytes"`
}

func (c *Collector) validate() error {
	u, err := url.Parse(c.Endpoint)
	if err != nil || u.Scheme != "https" || u.Host == "" || u.User != nil ||
		u.RawQuery != "" || u.Fragment != "" || u.Path != "/api/v1/agent/work-log" {
		return errors.New("work log endpoint must be HTTPS /api/v1/agent/work-log")
	}
	if c.AgentID == "" || c.Token == "" || strings.ContainsAny(c.AgentID+c.Token, "\r\n") {
		return errors.New("agent identity is required")
	}
	if c.Directory == "" {
		return errors.New("work log directory is required")
	}
	return nil
}

// Scan reads only regular, bounded Markdown files directly inside Directory.
// Failed sends remain eligible for the next scan.
func (c *Collector) Scan(ctx context.Context) error {
	if err := c.validate(); err != nil {
		return err
	}
	entries, err := os.ReadDir(c.Directory)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return fmt.Errorf("read work log directory: %w", err)
	}
	if c.seen == nil {
		c.seen = make(map[string]string)
	}
	var firstErr error
	for _, entry := range entries {
		name := entry.Name()
		if !filenamePattern.MatchString(name) || !entry.Type().IsRegular() {
			continue
		}
		path := filepath.Join(c.Directory, name)
		info, err := entry.Info()
		if err != nil || !info.Mode().IsRegular() || info.Size() > maxNoteSize {
			continue
		}
		file, err := os.Open(path)
		if err != nil {
			firstErr = err
			continue
		}
		// A changed or replaced entry must be observed on the next scan.
		opened, statErr := file.Stat()
		if statErr != nil || !opened.Mode().IsRegular() || !os.SameFile(info, opened) {
			file.Close()
			continue
		}
		data, readErr := io.ReadAll(io.LimitReader(file, maxNoteSize+1))
		file.Close()
		if readErr != nil || len(data) > maxNoteSize {
			continue
		}
		digest := sha256.Sum256(data)
		checksum := hex.EncodeToString(digest[:])
		if c.seen[name] == checksum {
			continue
		}
		report := Report{AgentID: c.AgentID, DocPath: "osc_note/" + name,
			Filename: name, ChecksumSHA256: checksum, SizeBytes: len(data)}
		if err := c.send(ctx, report); err != nil {
			if firstErr == nil {
				firstErr = err
			}
			continue
		}
		c.seen[name] = checksum
	}
	return firstErr
}

func (c *Collector) send(ctx context.Context, report Report) error {
	body, err := json.Marshal(report)
	if err != nil {
		return err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, c.Endpoint, bytes.NewReader(body))
	if err != nil {
		return errors.New("invalid work log request")
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Authorization", "Bearer "+c.Token)
	req.Header.Set("X-Agent-ID", c.AgentID)
	client := c.Client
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
		return errors.New("work log registration request failed")
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("work log registration rejected: HTTP %d", resp.StatusCode)
	}
	return nil
}

// Run scans immediately, then once per second until cancellation.
func (c *Collector) Run(ctx context.Context, onError func(error)) {
	scan := func() {
		if err := c.Scan(ctx); err != nil && ctx.Err() == nil && onError != nil {
			onError(err)
		}
	}
	scan()
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			scan()
		}
	}
}

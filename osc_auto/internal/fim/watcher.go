package fim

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
	"runtime"
	"strings"
	"time"

	"github.com/fsnotify/fsnotify"
	"omnisight/osc_auto/internal/config"
)

// Watcher observes sensitive host files and forwards their new digest to SIEM.
type Watcher struct {
	Paths    []string
	Endpoint string
	AgentID  string
	Token    string
	Client   *http.Client
}

type auditRecord struct {
	Path      string    `json:"path"`
	Action    string    `json:"action"`
	SHA256    string    `json:"sha256"`
	Timestamp time.Time `json:"timestamp"`
}

type siemEvent struct {
	Agent struct {
		ID string `json:"id"`
	} `json:"agent"`
	Rule struct {
		ID          string `json:"id"`
		Level       int    `json:"level"`
		Description string `json:"description"`
	} `json:"rule"`
	FullLog string `json:"full_log"`
}

func DefaultPaths() []string {
	if runtime.GOOS == "windows" {
		return []string{`C:\Windows\System32\drivers\etc\hosts`}
	}
	return []string{"/etc/passwd", "/etc/shadow"}
}

func (w *Watcher) Run(ctx context.Context, report func(error)) error {
	if report == nil {
		report = func(error) {}
	}
	u, err := url.Parse(w.Endpoint)
	if err != nil || u.Host == "" || !config.SecureAgentURL(u) || u.User != nil ||
		u.RawQuery != "" || u.Fragment != "" || u.Path != "/api/v1/se/siem/ingest" {
		return errors.New("FIM endpoint must use HTTPS or loopback and /api/v1/se/siem/ingest")
	}
	if w.AgentID == "" || w.Token == "" || strings.ContainsAny(w.Token, "\r\n") {
		return errors.New("FIM agent ID and SIEM token are required")
	}
	paths := w.Paths
	if len(paths) == 0 {
		paths = DefaultPaths()
	}
	files := make(map[string]struct{}, len(paths))
	dirs := make(map[string]struct{}, len(paths))
	for _, path := range paths {
		if path == "" || !filepath.IsAbs(path) {
			return errors.New("FIM path must be absolute")
		}
		absolute, err := filepath.Abs(path)
		if err != nil {
			return errors.New("invalid FIM path")
		}
		absolute = filepath.Clean(absolute)
		files[matchPath(absolute)] = struct{}{}
		dirs[filepath.Dir(absolute)] = struct{}{}
	}
	watcher, err := fsnotify.NewWatcher()
	if err != nil {
		return fmt.Errorf("create FIM watcher: %w", err)
	}
	defer watcher.Close()
	for dir := range dirs {
		if err := watcher.Add(dir); err != nil {
			return fmt.Errorf("watch FIM directory %s: %w", dir, err)
		}
	}
	queue := make(chan auditRecord, 64)
	done := make(chan struct{})
	go func() {
		defer close(done)
		for record := range queue {
			requestCtx, cancel := context.WithTimeout(ctx, 10*time.Second)
			err := w.send(requestCtx, record)
			cancel()
			if err != nil && ctx.Err() == nil {
				report(err)
			}
		}
	}()
	defer func() { close(queue); <-done }()
	for {
		select {
		case <-ctx.Done():
			return nil
		case event, ok := <-watcher.Events:
			if !ok {
				return errors.New("FIM watcher closed")
			}
			path := filepath.Clean(event.Name)
			if _, monitored := files[matchPath(path)]; !monitored || event.Op&(fsnotify.Write|fsnotify.Create|fsnotify.Chmod|fsnotify.Rename) == 0 {
				continue
			}
			// A rename/removal may be followed by an atomic replacement. The
			// directory watch will also report the newly created target.
			file, err := os.Open(path)
			if errors.Is(err, os.ErrNotExist) {
				continue
			}
			if err != nil {
				report(fmt.Errorf("read FIM target %s: %w", path, err))
				continue
			}
			hash := sha256.New()
			_, err = io.Copy(hash, file)
			closeErr := file.Close()
			if err != nil || closeErr != nil {
				report(fmt.Errorf("hash FIM target %s: %v %v", path, err, closeErr))
				continue
			}
			record := auditRecord{Path: path, Action: "modified", SHA256: hex.EncodeToString(hash.Sum(nil)), Timestamp: time.Now().UTC()}
			// A bounded queue keeps backend latency away from file detection.
			select {
			case queue <- record:
			default:
				report(errors.New("FIM SIEM queue full; audit event dropped"))
			}
		case err, ok := <-watcher.Errors:
			if !ok {
				return errors.New("FIM watcher error channel closed")
			}
			report(fmt.Errorf("FIM watcher: %w", err))
		}
	}
}

func matchPath(path string) string {
	if runtime.GOOS == "windows" {
		return strings.ToLower(path)
	}
	return path
}

func (w *Watcher) send(ctx context.Context, record auditRecord) error {
	logBody, err := json.Marshal(record)
	if err != nil {
		return errors.New("encode FIM audit record")
	}
	var event siemEvent
	event.Agent.ID = w.AgentID
	event.Rule.ID = "fim.file_modified"
	event.Rule.Level = 10
	event.Rule.Description = "Sensitive host file modified"
	event.FullLog = string(logBody)
	body, err := json.Marshal(event)
	if err != nil {
		return errors.New("encode FIM SIEM event")
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, w.Endpoint, bytes.NewReader(body))
	if err != nil {
		return errors.New("prepare FIM SIEM request")
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Authorization", "Bearer "+w.Token)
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
		return errors.New("send FIM SIEM event failed")
	}
	defer resp.Body.Close()
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("FIM SIEM event rejected: HTTP %d", resp.StatusCode)
	}
	return nil
}

package telemetry

import (
	"context"
	"encoding/json"
	"errors"
	"log/slog"
	"net"
	"net/http"
	"net/netip"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"

	"omnisight/osc_auto/internal/security"
)

const (
	workerLimit     = 16
	batchSize       = 64
	refreshInterval = 15 * time.Second
)

type Target struct {
	Kind string `json:"type"`
	URL  string `json:"target_url"`
}

type Monitor struct {
	Target
	ID       string `json:"monitor_id"`
	Interval int    `json:"interval_sec"`
	Timeout  int    `json:"timeout_sec"`
}

type Check struct {
	ID             string    `json:"check_id"`
	MonitorID      string    `json:"monitor_id"`
	StatusCode     *int      `json:"status_code"`
	ResponseTimeMS int64     `json:"response_time_ms"`
	IsUp           bool      `json:"is_up"`
	CheckedAt      time.Time `json:"checked_at"`
}

type Backend interface {
	MonitoringTargets(ctx context.Context, allowed []Target) ([]Monitor, error)
	SendMonitorChecks(ctx context.Context, checks []Check) error
}

type Engine struct {
	backend   Backend
	allowed   map[Target]struct{}
	targets   []Target
	dnsServer string
	http      *http.Client
	logger    *slog.Logger
}

func New(backend Backend, allowlist, dnsServer string, logger *slog.Logger) (*Engine, error) {
	var targets []Target
	if err := json.Unmarshal([]byte(allowlist), &targets); err != nil || len(targets) == 0 || len(targets) > 128 {
		return nil, errors.New("AGENT_PROBE_ALLOWLIST must contain 1 to 128 typed targets")
	}
	allowed := make(map[Target]struct{}, len(targets))
	for _, target := range targets {
		if !target.valid() {
			return nil, errors.New("invalid target in AGENT_PROBE_ALLOWLIST")
		}
		if target.Kind == "dns" {
			resolver, err := netip.ParseAddrPort(dnsServer)
			if err != nil || resolver.Port() == 0 || resolver.Addr().IsUnspecified() {
				return nil, errors.New("AGENT_PROBE_DNS_SERVER must be a resolver IP and port")
			}
		}
		allowed[target] = struct{}{}
	}

	return &Engine{
		backend: backend, allowed: allowed, targets: targets, dnsServer: dnsServer, logger: logger,
		http: &http.Client{
			Transport: &http.Transport{
				DialContext:            (&net.Dialer{}).DialContext,
				DisableCompression:     true,
				MaxIdleConns:           workerLimit,
				MaxIdleConnsPerHost:    2,
				IdleConnTimeout:        30 * time.Second,
				MaxResponseHeaderBytes: 32 * 1024,
			},
			CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
		},
	}, nil
}

func (target Target) valid() bool {
	raw := target.URL
	if len(raw) == 0 || len(raw) > 2048 || strings.ContainsAny(raw, " \\\t\r\n\x00") {
		return false
	}
	switch target.Kind {
	case "http", "https":
		u, err := url.Parse(raw)
		if err != nil || u.Hostname() == "" || u.User != nil || strings.Contains(raw, "#") {
			return false
		}
		if port := u.Port(); port != "" && !validPort(port) {
			return false
		}
		return u.Scheme == "https" || (target.Kind == "http" && u.Scheme == "http")
	case "tcp":
		host, port, err := net.SplitHostPort(raw)
		return err == nil && validPort(port) && validHost(host)
	case "icmp":
		return validHost(raw)
	case "dns":
		return validDNSName(raw) && net.ParseIP(raw) == nil
	}
	return false
}

func validPort(port string) bool {
	value, err := strconv.ParseUint(port, 10, 16)
	return err == nil && value > 0
}

func validHost(value string) bool {
	return net.ParseIP(value) != nil || validDNSName(value)
}

func validDNSName(value string) bool {
	value = strings.TrimSuffix(value, ".")
	if len(value) == 0 || len(value) > 253 {
		return false
	}
	for _, label := range strings.Split(value, ".") {
		if len(label) == 0 || len(label) > 63 || label[0] == '-' || label[len(label)-1] == '-' {
			return false
		}
		for _, c := range strings.ToLower(label) {
			if !(c >= 'a' && c <= 'z' || c >= '0' && c <= '9' || c == '-') {
				return false
			}
		}
	}
	return true
}

type schedule struct {
	monitor Monitor
	next    time.Time
}

func (e *Engine) Run(ctx context.Context) {
	var running sync.WaitGroup
	updates := make(chan []Monitor)
	checks := make(chan Check, 256)
	finished := make(chan string, workerLimit)
	running.Go(func() { e.refresh(ctx, updates) })
	running.Go(func() { e.send(ctx, checks) })
	defer func() {
		running.Wait()
		e.http.CloseIdleConnections()
	}()

	schedules := make(map[string]*schedule)
	inFlight := make(map[string]bool)
	var lastRefresh time.Time
	ticker := time.NewTicker(250 * time.Millisecond)
	defer ticker.Stop()
	for ctx.Err() == nil {
		select {
		case <-ctx.Done():
			return
		case monitors := <-updates:
			lastRefresh = time.Now()
			current := make(map[string]*schedule, len(monitors))
			for _, monitor := range monitors {
				if _, ok := e.allowed[monitor.Target]; !ok || monitor.ID == "" ||
					monitor.Interval < 1 || monitor.Interval > 86400 ||
					monitor.Timeout < 1 || monitor.Timeout > 30 || monitor.Timeout > monitor.Interval {
					continue
				}
				previous := schedules[monitor.ID]
				if previous != nil && previous.monitor == monitor {
					current[monitor.ID] = previous
				} else {
					current[monitor.ID] = &schedule{monitor: monitor}
				}
			}
			schedules = current
		case id := <-finished:
			delete(inFlight, id)
		case <-ticker.C:
			now := time.Now()
			if now.Sub(lastRefresh) >= 3*refreshInterval {
				clear(schedules)
			}
			for id, entry := range schedules {
				if len(inFlight) >= workerLimit || ctx.Err() != nil {
					break
				}
				if inFlight[id] || now.Before(entry.next) {
					continue
				}
				inFlight[id] = true
				entry.next = now.Add(time.Duration(entry.monitor.Interval) * time.Second)
				monitor := entry.monitor
				running.Go(func() {
					if check, err := e.check(ctx, monitor); err == nil {
						select {
						case checks <- check:
						case <-ctx.Done():
						}
					}
					finished <- monitor.ID
				})
			}
		}
	}
}

func (e *Engine) refresh(ctx context.Context, updates chan<- []Monitor) {
	ticker := time.NewTicker(refreshInterval)
	defer ticker.Stop()
	for ctx.Err() == nil {
		request, cancel := context.WithTimeout(ctx, 10*time.Second)
		targets, err := e.backend.MonitoringTargets(request, e.targets)
		cancel()
		if err == nil {
			select {
			case updates <- targets:
			case <-ctx.Done():
				return
			}
		} else if ctx.Err() == nil {
			e.logger.Warn("monitoring target refresh failed", "error", err)
		}
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
		}
	}
}

func (e *Engine) send(ctx context.Context, checks <-chan Check) {
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	batch := make([]Check, 0, batchSize)
	for ctx.Err() == nil {
		select {
		case <-ctx.Done():
			return
		case check := <-checks:
			batch = append(batch, check)
			if len(batch) < batchSize {
				continue
			}
		case <-ticker.C:
			if len(batch) == 0 {
				continue
			}
		}
		request, cancel := context.WithTimeout(ctx, 30*time.Second)
		err := e.backend.SendMonitorChecks(request, batch)
		cancel()
		if err != nil && ctx.Err() == nil {
			e.logger.Warn("monitoring batch delivery failed", "count", len(batch), "error", err)
		}
		batch = batch[:0]
	}
}

func (e *Engine) check(parent context.Context, monitor Monitor) (Check, error) {
	id, err := security.UUIDNonce()
	if err != nil {
		return Check{}, err
	}
	ctx, cancel := context.WithTimeout(parent, time.Duration(monitor.Timeout)*time.Second)
	defer cancel()
	start := time.Now()
	up, status := e.probe(ctx, monitor.Target)
	end := time.Now()
	return Check{
		ID: id, MonitorID: monitor.ID, StatusCode: status,
		IsUp: up, ResponseTimeMS: end.Sub(start).Milliseconds(), CheckedAt: end.UTC(),
	}, parent.Err()
}

func (e *Engine) probe(ctx context.Context, target Target) (bool, *int) {
	switch target.Kind {
	case "http", "https":
		request, err := http.NewRequestWithContext(ctx, http.MethodGet, target.URL, nil)
		if err != nil {
			return false, nil
		}
		response, err := e.http.Do(request)
		if err != nil {
			return false, nil
		}
		_ = response.Body.Close()
		code := response.StatusCode
		if code < 100 || code > 599 {
			return false, nil
		}
		return code >= 200 && code < 400, &code
	case "tcp":
		conn, err := (&net.Dialer{}).DialContext(ctx, "tcp", target.URL)
		if err != nil {
			return false, nil
		}
		_ = conn.Close()
		return true, nil
	case "icmp":
		ips, err := net.DefaultResolver.LookupNetIP(ctx, "ip", target.URL)
		return err == nil && len(ips) > 0 && ping(ctx, ips[0].Unmap()), nil
	case "dns":
		return resolveDNS(ctx, e.dnsServer, target.URL), nil
	default:
		return false, nil
	}
}

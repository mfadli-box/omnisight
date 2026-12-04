package probe

import (
	"context"
	"crypto/tls"
	"crypto/x509"
	"errors"
	"fmt"
	"math"
	"net"
	"net/http"
	"net/url"
	"os/exec"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"time"
)

const Timeout = 2 * time.Second

type Target struct {
	ID           string `json:"target_id"`
	Type         string `json:"target_type"`
	Endpoint     string `json:"endpoint_url"`
	ExpectedCode int    `json:"expected_code"`
	SSLWarnDays  int    `json:"ssl_warn_days"`
}

type Result struct {
	TargetID         string    `json:"target_id"`
	Status           string    `json:"status"`
	LatencyMS        int64     `json:"latency_ms"`
	HTTPStatusCode   *int      `json:"http_status_code,omitempty"`
	SSLDaysRemaining *int      `json:"ssl_days_remaining,omitempty"`
	CheckedAt        time.Time `json:"checked_at"`
}

func expiryDays(expiry, now time.Time) int {
	days := math.Floor(expiry.Sub(now).Seconds() / 86400)
	if days > math.MaxInt32 {
		return math.MaxInt32
	}
	if days < math.MinInt32 {
		return math.MinInt32
	}
	return int(days)
}

// Check runs only against literal IP addresses from a locally managed target list.
// Target fields never become shell commands or DNS names.
func Check(ctx context.Context, target Target) (result Result) {
	start := time.Now()
	result = Result{TargetID: target.ID, Status: "DOWN", CheckedAt: start.UTC()}
	defer func() { result.LatencyMS = time.Since(start).Milliseconds() }()
	ctx, cancel := context.WithTimeout(ctx, Timeout)
	defer cancel()
	address, ip, endpoint, err := parseTarget(target)
	if err != nil {
		return result
	}
	switch target.Type {
	case "ICMP_PING":
		args := []string{"-n", "-c", "1", "-W", "1", ip.String()}
		if runtime.GOOS == "windows" {
			args = []string{"-n", "1", "-w", "1000", ip.String()}
		}
		cmd := exec.CommandContext(ctx, "ping", args...)
		cmd.Stdin, cmd.Stdout, cmd.Stderr = nil, nil, nil
		if cmd.Run() == nil {
			result.Status = "UP"
		}
	case "TCP":
		conn, err := (&net.Dialer{}).DialContext(ctx, "tcp", address)
		if err == nil {
			conn.Close()
			result.Status = "UP"
		}
	case "HTTP", "HTTPS":
		var days *int
		transport := &http.Transport{Proxy: nil, DisableKeepAlives: true, DialContext: (&net.Dialer{}).DialContext}
		if target.Type == "HTTPS" {
			roots, err := x509.SystemCertPool()
			if err != nil {
				return result
			}
			transport.TLSClientConfig = &tls.Config{
				MinVersion: tls.VersionTLS12,
				// VerifyConnection validates the chain after recording the peer's expiry.
				InsecureSkipVerify: true,
				VerifyConnection: func(state tls.ConnectionState) error {
					if len(state.PeerCertificates) == 0 {
						return errors.New("missing peer certificate")
					}
					cert := state.PeerCertificates[0]
					remaining := expiryDays(cert.NotAfter, time.Now())
					days = &remaining
					intermediates := x509.NewCertPool()
					for _, intermediate := range state.PeerCertificates[1:] {
						intermediates.AddCert(intermediate)
					}
					_, err := cert.Verify(x509.VerifyOptions{Roots: roots, Intermediates: intermediates,
						DNSName: ip.String(), KeyUsages: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth}})
					return err
				},
			}
		}
		client := &http.Client{Timeout: Timeout, Transport: transport, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
		defer transport.CloseIdleConnections()
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, endpoint, nil)
		if err != nil {
			return result
		}
		resp, err := client.Do(req)
		result.SSLDaysRemaining = days
		if err != nil {
			return result
		}
		resp.Body.Close()
		result.HTTPStatusCode = &resp.StatusCode
		expected := target.ExpectedCode
		if expected == 0 {
			expected = 200
		}
		if resp.StatusCode == expected {
			result.Status = "UP"
			if days != nil && *days <= target.SSLWarnDays {
				result.Status = "SSL_WARN"
			}
		}
	}
	return result
}

func parseTarget(t Target) (string, net.IP, string, error) {
	if t.ID == "" {
		return "", nil, "", errors.New("target ID is required")
	}
	if t.Type == "ICMP_PING" {
		ip := net.ParseIP(t.Endpoint)
		if ip == nil {
			return "", nil, "", errors.New("ICMP target must be an IP")
		}
		return "", ip, "", nil
	}
	if t.Type == "TCP" {
		host, port, err := net.SplitHostPort(t.Endpoint)
		ip := net.ParseIP(host)
		p, parseErr := strconv.Atoi(port)
		if err != nil || parseErr != nil || ip == nil || p < 1 || p > 65535 {
			return "", nil, "", errors.New("TCP target must be IP:port")
		}
		if p != 80 && p != 443 && p != 22 && p != 5432 {
			return "", nil, "", errors.New("TCP port is not allowed")
		}
		return t.Endpoint, ip, "", nil
	}
	if t.Type != "HTTP" && t.Type != "HTTPS" {
		return "", nil, "", errors.New("unsupported target type")
	}
	u, err := url.Parse(t.Endpoint)
	if err != nil || !strings.EqualFold(u.Scheme, t.Type) || u.User != nil || u.Fragment != "" {
		return "", nil, "", errors.New("invalid HTTP target")
	}
	ip := net.ParseIP(u.Hostname())
	if ip == nil {
		return "", nil, "", errors.New("HTTP target must use an IP")
	}
	port := u.Port()
	if port == "" {
		if t.Type == "HTTPS" {
			port = "443"
		} else {
			port = "80"
		}
	}
	p, err := strconv.Atoi(port)
	if err != nil || p < 1 || p > 65535 {
		return "", nil, "", fmt.Errorf("invalid port: %q", port)
	}
	return net.JoinHostPort(ip.String(), port), ip, u.String(), nil
}

// CheckAll bounds concurrent probes while preserving the input order.
func CheckAll(ctx context.Context, targets []Target) []Result {
	results := make([]Result, len(targets))
	sem := make(chan struct{}, 100)
	var wg sync.WaitGroup
	for i, target := range targets {
		wg.Add(1)
		go func(i int, target Target) {
			defer wg.Done()
			select {
			case sem <- struct{}{}:
				defer func() { <-sem }()
				results[i] = Check(ctx, target)
			case <-ctx.Done():
				results[i] = Result{TargetID: target.ID, Status: "DOWN", CheckedAt: time.Now().UTC()}
			}
		}(i, target)
	}
	wg.Wait()
	return results
}

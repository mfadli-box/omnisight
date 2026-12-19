package transport

import (
	"bytes"
	"context"
	"crypto/sha256"
	"crypto/tls"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"

	"omnisight/osc_auto/internal/security"
)

type Client struct {
	RuntimeMode string
	Deployment  string
	Endpoint    *url.URL
	secondary   *url.URL
	delivery    sync.Mutex
	pending     backlog
	AgentID     string
	Key         []byte
	HTTP        *http.Client
}

func parseEndpoint(endpoint string) (*url.URL, error) {
	u, err := url.Parse(endpoint)
	if err != nil || u.Scheme != "https" || u.Hostname() == "" || u.User != nil || u.Fragment != "" || u.RawQuery != "" || u.ForceQuery || u.Opaque != "" {
		return nil, fmt.Errorf("endpoint must be an HTTPS URL without credentials, query or fragment")
	}
	return u, nil
}

func New(endpoint, agentID string, key []byte) (*Client, error) {
	return NewWithBackup(endpoint, "", agentID, key)
}

func NewWithBackup(endpoint, backup, agentID string, key []byte) (*Client, error) {
	u, err := parseEndpoint(endpoint)
	if err != nil {
		return nil, err
	}
	var secondary *url.URL
	if backup != "" {
		secondary, err = parseEndpoint(backup)
		if err != nil {
			return nil, err
		}
		if strings.EqualFold(secondary.Host, u.Host) {
			return nil, errors.New("duplicate telemetry endpoint")
		}
	}
	if agentID == "" || len(agentID) > 128 {
		return nil, fmt.Errorf("invalid agent ID")
	}
	for _, r := range agentID {
		valid := r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' || r == '-' || r == '_'
		if !valid {
			return nil, fmt.Errorf("invalid agent ID")
		}
	}
	return &Client{Endpoint: u, secondary: secondary, AgentID: agentID, Key: key, HTTP: &http.Client{
		Timeout:       10 * time.Second,
		Transport:     &http.Transport{Proxy: http.ProxyFromEnvironment, DialContext: (&net.Dialer{Timeout: 5 * time.Second, KeepAlive: 30 * time.Second}).DialContext, TLSHandshakeTimeout: 5 * time.Second, MaxIdleConns: 2, IdleConnTimeout: 30 * time.Second},
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}}, nil
}

func (c *Client) Send(ctx context.Context, body []byte) error {
	return c.send(ctx, c.Endpoint, body)
}

func (c *Client) send(ctx context.Context, endpoint *url.URL, body []byte) error {
	for attempt := 0; attempt < 4; attempt++ {
		retry, err := c.post(ctx, endpoint, body, nil)
		if err == nil {
			return nil
		}
		if !retry || attempt == 3 {
			return err
		}
		timer := time.NewTimer(time.Second << attempt)
		select {
		case <-ctx.Done():
			timer.Stop()
			return ctx.Err()
		case <-timer.C:
		}
	}
	return fmt.Errorf("request failed")
}

func (c *Client) post(ctx context.Context, endpoint *url.URL, body []byte, read func(io.Reader) error) (bool, error) {
	timestamp := strconv.FormatInt(time.Now().Unix(), 10)
	uuidNonce, err := security.UUIDNonce()
	if err != nil {
		return false, err
	}
	digest := sha256.Sum256([]byte(uuidNonce))
	nonce := hex.EncodeToString(digest[:])
	signature, err := security.GenerateSignature([]byte(c.AgentID), []byte(timestamp), []byte(uuidNonce), body, string(c.Key))
	if err != nil {
		return false, err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint.String(), bytes.NewReader(body))
	if err != nil {
		return false, err
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Agent-ID", c.AgentID)
	req.Header.Set("X-Timestamp", timestamp)
	req.Header.Set("X-Nonce", uuidNonce)
	req.Header.Set("X-Signature", signature)
	req.Header.Set("X-Agent-Nonce", nonce)
	req.Header.Set("X-Agent-Timestamp", timestamp)
	req.Header.Set("Authorization", "HMAC-SHA256 "+security.Signature(c.Key, c.AgentID, req.Method, req.URL.RequestURI(), timestamp, nonce, body))
	resp, err := c.HTTP.Do(req)
	if err != nil {
		var invalid *tls.CertificateVerificationError
		if errors.As(err, &invalid) {
			return false, errors.New("telemetry TLS verification failed")
		}
		return true, fmt.Errorf("telemetry request failed: %w", err)
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode >= 200 && resp.StatusCode < 300 && read != nil {
		return false, read(resp.Body)
	}
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
	if resp.StatusCode >= 200 && resp.StatusCode < 300 {
		return false, nil
	}
	if resp.StatusCode == 429 {
		return true, errThrottled
	}
	return resp.StatusCode >= 500, fmt.Errorf("telemetry endpoint returned HTTP %d", resp.StatusCode)
}

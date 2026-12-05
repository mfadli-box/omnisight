package store

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"
)

const (
	MaxTargets   = 64
	CheckTimeout = 2 * time.Second
)

var uuidPattern = regexp.MustCompile(`(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`)

// Target is provisioned locally. equipment_id refers to dat_store_pos.id for POS,
// printers and scanners, or dat_store_edc.id for EDC terminals.
type Target struct {
	TargetID    string `json:"target_id"`
	StoreID     string `json:"store_id"`
	EquipmentID string `json:"equipment_id"`
	Kind        string `json:"kind"`
	Transport   string `json:"transport"`
	Address     string `json:"address,omitempty"`
	DevicePath  string `json:"device_path,omitempty"`
	BankName    string `json:"bank_name,omitempty"`
}

type Result struct {
	TargetID    string    `json:"target_id"`
	StoreID     string    `json:"store_id"`
	EquipmentID string    `json:"equipment_id"`
	Kind        string    `json:"kind"`
	Status      string    `json:"status"`
	CheckedAt   time.Time `json:"checked_at"`
	LatencyMS   int64     `json:"latency_ms"`
}

func (t Target) validate() error {
	if len(t.TargetID) == 0 || len(t.TargetID) > 100 || !uuidPattern.MatchString(t.StoreID) || !uuidPattern.MatchString(t.EquipmentID) {
		return errors.New("target ID and CMDB UUIDs are required")
	}
	switch t.Kind {
	case "POS_PC", "PRINTER", "SCANNER", "EDC":
	default:
		return errors.New("unsupported equipment kind")
	}
	if t.Kind == "EDC" {
		switch strings.ToUpper(t.BankName) {
		case "BCA", "MANDIRI", "BRI":
		default:
			return errors.New("unsupported EDC bank")
		}
	} else if t.BankName != "" {
		return errors.New("bank name applies only to EDC")
	}
	switch t.Transport {
	case "TCP":
		if t.DevicePath != "" {
			return errors.New("TCP target cannot have a device path")
		}
		host, port, err := net.SplitHostPort(t.Address)
		if err != nil || net.ParseIP(host) == nil || port == "" {
			return errors.New("TCP address must be a literal IP and port")
		}
		// LookupPort also accepts service names, so require a numeric port here.
		numeric, err := strconv.Atoi(port)
		if err != nil || numeric < 1 || numeric > 65535 || strconv.Itoa(numeric) != port {
			return errors.New("TCP port must be numeric and between 1 and 65535")
		}
	case "USB":
		if t.Kind != "PRINTER" && t.Kind != "SCANNER" {
			return errors.New("USB transport is supported only for printers and scanners")
		}
		if t.Address != "" || !filepath.IsAbs(t.DevicePath) {
			return errors.New("USB target requires an absolute device path")
		}
	default:
		return errors.New("unsupported transport")
	}
	return nil
}

func LoadTargets(path string) ([]Target, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, errors.New("open store equipment targets failed")
	}
	defer f.Close()
	var targets []Target
	decoder := json.NewDecoder(io.LimitReader(f, 1<<20))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&targets); err != nil {
		return nil, errors.New("invalid store equipment target file")
	}
	var trailing any
	if decoder.Decode(&trailing) != io.EOF {
		return nil, errors.New("store equipment target file has trailing data")
	}
	if len(targets) > MaxTargets {
		return nil, errors.New("store equipment target limit exceeded")
	}
	seen := make(map[string]bool, len(targets))
	for _, target := range targets {
		if err := target.validate(); err != nil {
			return nil, fmt.Errorf("invalid store equipment target: %w", err)
		}
		if seen[target.TargetID] {
			return nil, errors.New("duplicate store equipment target ID")
		}
		seen[target.TargetID] = true
	}
	return targets, nil
}

func Check(ctx context.Context, target Target) (result Result) {
	start := time.Now()
	result = Result{TargetID: target.TargetID, StoreID: target.StoreID, EquipmentID: target.EquipmentID,
		Kind: target.Kind, Status: "OFFLINE", CheckedAt: start.UTC()}
	defer func() { result.LatencyMS = time.Since(start).Milliseconds() }()
	ctx, cancel := context.WithTimeout(ctx, CheckTimeout)
	defer cancel()
	switch target.Transport {
	case "TCP":
		conn, err := (&net.Dialer{Timeout: CheckTimeout}).DialContext(ctx, "tcp", target.Address)
		if err == nil {
			_ = conn.Close()
			result.Status = "ONLINE"
		}
	case "USB":
		if _, err := os.Stat(target.DevicePath); err == nil {
			result.Status = "ONLINE"
		}
	}
	return result
}

func CheckAll(ctx context.Context, targets []Target) []Result {
	results := make([]Result, len(targets))
	sem := make(chan struct{}, 32)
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
				return
			}
		}(i, target)
	}
	wg.Wait()
	return results
}

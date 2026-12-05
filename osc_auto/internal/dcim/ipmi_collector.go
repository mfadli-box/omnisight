package dcim

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"net/http"
	"net/url"
	"os/exec"
	"strconv"
	"strings"
	"time"

	"omnisight/osc_auto/internal/config"
)

// Reading contains only physical sensor values that were actually observed.
type Reading struct {
	CPUTemperatureC *float64 `json:"cpu_temperature_c,omitempty"`
	FanRPM          *float64 `json:"fan_rpm,omitempty"`
	PowerWatts      *float64 `json:"power_watts,omitempty"`
}

type Source interface {
	Collect(context.Context) (Reading, error)
}

// IPMI uses fixed, read-only local ipmitool commands. No network credentials
// or server-supplied arguments are passed to the executable.
type IPMI struct {
	Binary string
}

func (s IPMI) Collect(ctx context.Context) (Reading, error) {
	binary := s.Binary
	if binary == "" {
		binary = "ipmitool"
	}
	sensors, err := exec.CommandContext(ctx, binary, "sensor", "list").Output()
	if err != nil {
		return Reading{}, fmt.Errorf("read IPMI sensors: %w", err)
	}
	r := parseIPMISensors(string(sensors))
	// DCMI is optional on some BMCs. Sensor data remains useful without it.
	if power, err := exec.CommandContext(ctx, binary, "dcmi", "power", "reading").Output(); err == nil {
		r.PowerWatts = parseIPMIPower(string(power))
	}
	if r.CPUTemperatureC == nil && r.FanRPM == nil && r.PowerWatts == nil {
		return Reading{}, errors.New("no usable IPMI sensors")
	}
	return r, nil
}

func parseIPMISensors(raw string) Reading {
	var r Reading
	for _, line := range strings.Split(raw, "\n") {
		fields := strings.Split(line, "|")
		if len(fields) < 3 {
			continue
		}
		name := strings.ToLower(strings.TrimSpace(fields[0]))
		unit := strings.ToLower(strings.TrimSpace(fields[2]))
		value, err := strconv.ParseFloat(strings.TrimSpace(fields[1]), 64)
		if err != nil || math.IsNaN(value) || math.IsInf(value, 0) || value < 0 || value > 100000 {
			continue
		}
		switch {
		case strings.Contains(name, "cpu") && strings.Contains(unit, "degrees c"):
			if r.CPUTemperatureC == nil || value > *r.CPUTemperatureC {
				r.CPUTemperatureC = &value
			}
		case strings.Contains(name, "fan") && strings.Contains(unit, "rpm"):
			if r.FanRPM == nil {
				r.FanRPM = &value
			}
		case strings.Contains(unit, "watts") && (strings.Contains(name, "power") || strings.Contains(name, "pwr")):
			r.PowerWatts = &value
		}
	}
	return r
}

func parseIPMIPower(raw string) *float64 {
	for _, line := range strings.Split(raw, "\n") {
		parts := strings.SplitN(line, ":", 2)
		if len(parts) != 2 || !strings.EqualFold(strings.TrimSpace(parts[0]), "Instantaneous power reading") {
			continue
		}
		fields := strings.Fields(parts[1])
		if len(fields) < 2 || !strings.EqualFold(fields[1], "Watts") {
			return nil
		}
		value, err := strconv.ParseFloat(fields[0], 64)
		if err == nil && !math.IsNaN(value) && !math.IsInf(value, 0) && value >= 0 && value <= 100000 {
			return &value
		}
	}
	return nil
}

// OpenBMC reads Redfish Thermal and Power resources from a configured BMC.
type OpenBMC struct {
	BaseURL   string
	ChassisID string
	Username  string
	Password  string
	Client    *http.Client
}

func (s OpenBMC) Collect(ctx context.Context) (Reading, error) {
	base, err := url.Parse(s.BaseURL)
	if err != nil || base.Scheme != "https" || base.Host == "" || base.User != nil || base.RawQuery != "" || base.Fragment != "" || (base.Path != "" && base.Path != "/") {
		return Reading{}, errors.New("OpenBMC URL must be an HTTPS origin")
	}
	if s.Username == "" || s.Password == "" {
		return Reading{}, errors.New("OpenBMC credentials are required")
	}
	chassisID := s.ChassisID
	if chassisID == "" {
		chassisID = "1"
	}
	for _, c := range chassisID {
		if !((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '_') {
			return Reading{}, errors.New("invalid OpenBMC chassis ID")
		}
	}
	path := "/redfish/v1/Chassis/" + chassisID
	var thermal struct {
		Temperatures []struct {
			Name    string   `json:"Name"`
			Reading *float64 `json:"ReadingCelsius"`
		} `json:"Temperatures"`
		Fans []struct {
			Reading *float64 `json:"Reading"`
			Units   string   `json:"ReadingUnits"`
		} `json:"Fans"`
	}
	if err := s.get(ctx, base, path+"/Thermal", &thermal); err != nil {
		return Reading{}, err
	}
	r := Reading{}
	for _, sensor := range thermal.Temperatures {
		if strings.Contains(strings.ToLower(sensor.Name), "cpu") && valid(sensor.Reading) && (r.CPUTemperatureC == nil || *sensor.Reading > *r.CPUTemperatureC) {
			r.CPUTemperatureC = sensor.Reading
		}
	}
	for _, fan := range thermal.Fans {
		if strings.EqualFold(fan.Units, "RPM") && valid(fan.Reading) && r.FanRPM == nil {
			r.FanRPM = fan.Reading
		}
	}
	var power struct {
		PowerControl []struct {
			PowerConsumedWatts *float64 `json:"PowerConsumedWatts"`
		} `json:"PowerControl"`
	}
	if err := s.get(ctx, base, path+"/Power", &power); err != nil {
		return Reading{}, err
	}
	for _, reading := range power.PowerControl {
		if valid(reading.PowerConsumedWatts) {
			r.PowerWatts = reading.PowerConsumedWatts
			break
		}
	}
	if r.CPUTemperatureC == nil && r.FanRPM == nil && r.PowerWatts == nil {
		return Reading{}, errors.New("no usable OpenBMC sensors")
	}
	return r, nil
}

func valid(value *float64) bool {
	return value != nil && !math.IsNaN(*value) && !math.IsInf(*value, 0) && *value >= 0 && *value <= 100000
}

func (s OpenBMC) get(ctx context.Context, base *url.URL, path string, target any) error {
	u := *base
	u.Path = path
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, u.String(), nil)
	if err != nil {
		return err
	}
	req.SetBasicAuth(s.Username, s.Password)
	req.Header.Set("Accept", "application/json")
	client := s.Client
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
		return errors.New("OpenBMC request failed")
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return fmt.Errorf("OpenBMC HTTP %d", resp.StatusCode)
	}
	decoder := json.NewDecoder(io.LimitReader(resp.Body, 1<<20))
	if err := decoder.Decode(target); err != nil {
		return errors.New("invalid OpenBMC response")
	}
	return nil
}

func postJSON(ctx context.Context, client *http.Client, endpoint, agentID string, secret []byte, value any) error {
	u, err := url.Parse(endpoint)
	if err != nil || u.Host == "" || !config.SecureAgentURL(u) || u.User != nil || u.RawQuery != "" || u.Fragment != "" {
		return errors.New("DCIM endpoint must use HTTPS or Docker loopback without query")
	}
	body, err := json.Marshal(value)
	if err != nil {
		return err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, bytes.NewReader(body))
	if err != nil {
		return err
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Agent-ID", agentID)
	req.Header.Set("X-Agent-Signature", signature(body, secret))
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
		return errors.New("DCIM request failed")
	}
	defer resp.Body.Close()
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 1024))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("DCIM HTTP %d", resp.StatusCode)
	}
	return nil
}

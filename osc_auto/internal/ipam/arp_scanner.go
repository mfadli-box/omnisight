package ipam

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/netip"
	"os"
	"strings"
)

// Neighbor is a reachable entry already learned by the host kernel.
type Neighbor struct {
	IP  netip.Addr `json:"ip_address"`
	MAC string     `json:"mac_address"`
}

type Source interface {
	Neighbors(context.Context) ([]Neighbor, error)
}

type Device struct {
	IP  string `json:"ip_address"`
	MAC string `json:"mac_address"`
}

type Subnet struct {
	ID    string   `json:"subnet_id"`
	CIDR  string   `json:"cidr"`
	Known []Device `json:"known_devices"`
}

type Observation struct {
	SubnetID   string `json:"subnet_id"`
	IPAddress  string `json:"ip_address"`
	MACAddress string `json:"mac_address"`
	Reason     string `json:"reason"`
}

func normalizeMAC(value string) (string, error) {
	value = strings.ToLower(strings.ReplaceAll(strings.ReplaceAll(value, "-", ""), ":", ""))
	if len(value) != 12 {
		return "", errors.New("invalid MAC length")
	}
	for _, c := range value {
		if !strings.ContainsRune("0123456789abcdef", c) {
			return "", errors.New("invalid MAC digit")
		}
	}
	return strings.Join([]string{value[0:2], value[2:4], value[4:6], value[6:8], value[8:10], value[10:12]}, ":"), nil
}

func parseNeighbor(ip, mac string) (Neighbor, bool) {
	addr, err := netip.ParseAddr(strings.Trim(ip, "[]"))
	if err != nil || !addr.IsValid() || addr.IsMulticast() || addr.IsUnspecified() {
		return Neighbor{}, false
	}
	normalized, err := normalizeMAC(mac)
	if err != nil || normalized == "00:00:00:00:00:00" || normalized == "ff:ff:ff:ff:ff:ff" {
		return Neighbor{}, false
	}
	return Neighbor{IP: addr.WithZone("").Unmap(), MAC: normalized}, true
}

func parseARP(data []byte) []Neighbor {
	var entries []Neighbor
	scanner := bufio.NewScanner(bytes.NewReader(data))
	for scanner.Scan() {
		fields := strings.Fields(scanner.Text())
		if len(fields) < 6 || fields[2] != "0x2" {
			continue
		}
		if entry, ok := parseNeighbor(fields[0], fields[3]); ok {
			entries = append(entries, entry)
		}
	}
	return entries
}

func parseNeighbors(data []byte) []Neighbor {
	var entries []Neighbor
	scanner := bufio.NewScanner(bytes.NewReader(data))
	for scanner.Scan() {
		fields := strings.Fields(scanner.Text())
		if len(fields) == 0 || !activeState(fields[len(fields)-1]) {
			continue
		}
		for i := 0; i+1 < len(fields); i++ {
			if strings.EqualFold(fields[i], "lladdr") {
				if entry, ok := parseNeighbor(fields[0], fields[i+1]); ok {
					entries = append(entries, entry)
				}
				break
			}
		}
	}
	return entries
}

func activeState(state string) bool {
	switch strings.ToUpper(state) {
	case "REACHABLE", "DELAY", "PROBE", "PERMANENT":
		return true
	default:
		return false
	}
}

func LoadSubnets(path string) ([]Subnet, error) {
	file, err := os.Open(path)
	if err != nil {
		return nil, fmt.Errorf("open IPAM inventory: %w", err)
	}
	defer file.Close()
	info, err := file.Stat()
	if err != nil || info.Size() > 1<<20 {
		return nil, errors.New("IPAM inventory exceeds size limit")
	}
	decoder := json.NewDecoder(io.LimitReader(file, 1<<20))
	decoder.DisallowUnknownFields()
	var subnets []Subnet
	if err := decoder.Decode(&subnets); err != nil {
		return nil, fmt.Errorf("decode IPAM inventory: %w", err)
	}
	var trailing any
	if decoder.Decode(&trailing) != io.EOF {
		return nil, errors.New("IPAM inventory has trailing data")
	}
	if subnets == nil || len(subnets) > 256 {
		return nil, errors.New("IPAM inventory must be an array of up to 256 subnets")
	}
	for _, subnet := range subnets {
		prefix, err := netip.ParsePrefix(subnet.CIDR)
		if err != nil || !prefix.IsValid() || prefix.Masked() != prefix || subnet.ID == "" || len(subnet.Known) > 65536 {
			return nil, errors.New("invalid IPAM subnet inventory")
		}
		for _, device := range subnet.Known {
			ip, err := netip.ParseAddr(device.IP)
			if err != nil || !prefix.Contains(ip) {
				return nil, errors.New("known device is outside its subnet")
			}
			if _, err := normalizeMAC(device.MAC); err != nil {
				return nil, errors.New("known device has invalid MAC")
			}
		}
	}
	return subnets, nil
}

// FindRogues compares a passive kernel snapshot with the configured IPAM inventory.
func FindRogues(entries []Neighbor, subnets []Subnet) ([]Observation, error) {
	var rogue []Observation
	seen := make(map[string]bool)
	for _, subnet := range subnets {
		prefix, err := netip.ParsePrefix(subnet.CIDR)
		if err != nil {
			return nil, errors.New("invalid IPAM subnet")
		}
		known := make(map[netip.Addr]string, len(subnet.Known))
		for _, device := range subnet.Known {
			ip, err := netip.ParseAddr(device.IP)
			if err != nil {
				return nil, errors.New("invalid known device IP")
			}
			mac, err := normalizeMAC(device.MAC)
			if err != nil {
				return nil, errors.New("invalid known device MAC")
			}
			known[ip.Unmap()] = mac
		}
		for _, entry := range entries {
			if !prefix.Contains(entry.IP) {
				continue
			}
			mac, err := normalizeMAC(entry.MAC)
			if err != nil {
				continue
			}
			key := subnet.ID + "/" + entry.IP.String() + "/" + mac
			if seen[key] {
				continue
			}
			seen[key] = true
			expected, exists := known[entry.IP]
			reason := ""
			if !exists {
				reason = "UNKNOWN_IP"
			} else if expected != mac {
				reason = "MAC_MISMATCH"
			}
			if reason != "" {
				rogue = append(rogue, Observation{SubnetID: subnet.ID, IPAddress: entry.IP.String(), MACAddress: mac, Reason: reason})
			}
		}
	}
	return rogue, nil
}

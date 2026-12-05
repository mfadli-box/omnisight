//go:build windows

package ipam

import (
	"bufio"
	"bytes"
	"context"
	"errors"
	"os/exec"
	"strings"
)

type KernelSource struct{}

func (KernelSource) Neighbors(ctx context.Context) ([]Neighbor, error) {
	arp, err := exec.CommandContext(ctx, "arp.exe", "-a").Output()
	if err != nil {
		return nil, errors.New("read kernel ARP table failed")
	}
	entries := parseWindowsNeighbors(arp)
	ndp, err := exec.CommandContext(ctx, "netsh.exe", "interface", "ipv6", "show", "neighbors").Output()
	if err != nil {
		return nil, errors.New("read kernel NDP table failed")
	}
	return append(entries, parseWindowsNeighbors(ndp)...), nil
}

func parseWindowsNeighbors(data []byte) []Neighbor {
	var entries []Neighbor
	scanner := bufio.NewScanner(bytes.NewReader(data))
	for scanner.Scan() {
		fields := strings.Fields(scanner.Text())
		if len(fields) == 0 || strings.EqualFold(fields[len(fields)-1], "stale") || strings.EqualFold(fields[len(fields)-1], "unreachable") {
			continue
		}
		for i := 0; i+1 < len(fields); i++ {
			if entry, ok := parseNeighbor(fields[i], fields[i+1]); ok {
				entries = append(entries, entry)
				break
			}
		}
	}
	return entries
}

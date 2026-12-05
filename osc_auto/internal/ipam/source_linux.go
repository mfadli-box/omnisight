//go:build linux

package ipam

import (
	"context"
	"errors"
	"os"
	"os/exec"
)

type KernelSource struct{}

func (KernelSource) Neighbors(ctx context.Context) ([]Neighbor, error) {
	arp, err := os.ReadFile("/proc/net/arp")
	if err != nil {
		return nil, errors.New("read kernel ARP table failed")
	}
	entries := parseARP(arp)
	// The kernel exposes IPv6 neighbor state through netlink; ip reads it without probing.
	ipPath, err := exec.LookPath("ip")
	if err != nil {
		return nil, errors.New("iproute2 is required to read kernel NDP table")
	}
	output, err := exec.CommandContext(ctx, ipPath, "-6", "neigh", "show").Output()
	if err != nil {
		return nil, errors.New("read kernel NDP table failed")
	}
	return append(entries, parseNeighbors(output)...), nil
}

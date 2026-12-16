//go:build !linux && !windows

package telemetry

import (
	"context"
	"net/netip"
)

func ping(context.Context, netip.Addr) bool { return false }

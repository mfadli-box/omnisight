//go:build !windows

package docker

import (
	"context"
	"net"
)

func defaultSocketPath() string { return socketPath }

func dialSocket(ctx context.Context, path string) (net.Conn, error) {
	return (&net.Dialer{}).DialContext(ctx, "unix", path)
}

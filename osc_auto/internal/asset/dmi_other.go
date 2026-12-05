//go:build !linux && !windows

package asset

import (
	"context"
	"errors"
)

func auditPlatform(ctx context.Context) (Inventory, error) {
	return Inventory{}, errors.New("asset inventory is supported on Linux and Windows")
}

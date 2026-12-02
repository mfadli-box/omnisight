package logrotator

import (
	"context"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"time"
)

// Run delegates host log rotation to logrotate. The systemd timer runs this
// once per minute; logrotate itself decides whether size or date requires a
// rotation and maintains its state across restarts.
func Run(ctx context.Context) error {
	if runtime.GOOS != "linux" {
		return fmt.Errorf("host log rotation requires Linux logrotate")
	}
	cmd := exec.CommandContext(ctx, "/usr/sbin/logrotate", "-s", "/var/lib/omnisight/logrotate.status", "/etc/omnisight/logrotate.conf")
	output, err := cmd.CombinedOutput()
	if err != nil {
		return fmt.Errorf("logrotate failed: %w: %s", err, output)
	}
	return prune("/var/log/omnisight", time.Now().UTC())
}

func prune(dir string, now time.Time) error {
	entries, err := os.ReadDir(dir)
	if os.IsNotExist(err) {
		return nil
	}
	if err != nil {
		return err
	}
	for _, entry := range entries {
		if !entry.Type().IsRegular() {
			continue
		}
		name := entry.Name()
		if !strings.HasPrefix(name, "osc_auto.log-") && !strings.HasPrefix(name, "osc_rest.log-") {
			continue
		}
		if !strings.HasSuffix(name, ".gz") {
			continue
		}
		stamp := strings.TrimSuffix(name[strings.Index(name, ".log-")+5:], ".gz")
		rotatedAt, err := time.Parse("20060102150405", stamp)
		if err != nil || !rotatedAt.Before(now.AddDate(0, 0, -14)) {
			continue
		}
		if err := os.Remove(filepath.Join(dir, name)); err != nil {
			return fmt.Errorf("remove expired log archive %s: %w", name, err)
		}
	}
	return nil
}

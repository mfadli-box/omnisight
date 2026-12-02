package logrotator

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestPruneExpiredArchivesOnly(t *testing.T) {
	dir := t.TempDir()
	files := []string{
		"osc_auto.log-20260101000000.gz",
		"osc_rest.log-20260101000000.gz",
		"osc_auto.log-20261201000000.gz",
		"other.log-20260101000000.gz",
		"osc_auto.log-20260101000000",
	}
	for _, name := range files {
		if err := os.WriteFile(filepath.Join(dir, name), []byte("log"), 0600); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.Symlink(filepath.Join(dir, files[0]), filepath.Join(dir, "osc_auto.log-20250101000000.gz")); err != nil {
		t.Fatal(err)
	}
	if err := prune(dir, time.Date(2026, 12, 2, 0, 0, 0, 0, time.UTC)); err != nil {
		t.Fatal(err)
	}
	for i, name := range files {
		_, err := os.Stat(filepath.Join(dir, name))
		if i < 2 && !os.IsNotExist(err) {
			t.Errorf("expired archive remains: %s", name)
		}
		if i >= 2 && err != nil {
			t.Errorf("unexpected removal: %s: %v", name, err)
		}
	}
	if _, err := os.Lstat(filepath.Join(dir, "osc_auto.log-20250101000000.gz")); err != nil {
		t.Errorf("symlink must not be removed: %v", err)
	}
}

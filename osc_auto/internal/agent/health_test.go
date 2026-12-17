package agent

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestHealthWindow(t *testing.T) {
	path := filepath.Join(t.TempDir(), "health")
	now := time.Now().Truncate(time.Second)
	if checkHealth(path, now) == nil {
		t.Fatal("missing marker accepted")
	}
	if err := os.WriteFile(path, nil, 0600); err != nil {
		t.Fatal(err)
	}
	for _, seconds := range []int{-1, 0, 150, 151} {
		stamp := now.Add(-time.Duration(seconds) * time.Second)
		if err := os.Chtimes(path, stamp, stamp); err != nil {
			t.Fatal(err)
		}
		if (checkHealth(path, now) == nil) != (seconds >= 0 && seconds <= 150) {
			t.Errorf("age %d", seconds)
		}
	}
}

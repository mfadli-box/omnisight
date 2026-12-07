package config

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestLoadInterval(t *testing.T) {
	keyFile := filepath.Join(t.TempDir(), "key")
	if err := os.WriteFile(keyFile, []byte("0123456789abcdef0123456789abcdef"), 0600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("AGENT_HMAC_KEY_FILE", keyFile)
	t.Setenv("AGENT_INTERVAL_SECONDS", "")
	cfg, err := Load()
	if err != nil {
		t.Fatal(err)
	}
	if cfg.Interval != 10*time.Second {
		t.Fatalf("default interval = %v", cfg.Interval)
	}
	t.Setenv("AGENT_INTERVAL_SECONDS", "2")
	cfg, err = Load()
	if err != nil || cfg.Interval != 2*time.Second {
		t.Fatalf("configured interval = %v, %v", cfg.Interval, err)
	}
	t.Setenv("AGENT_INTERVAL_SECONDS", "0")
	if _, err := Load(); err == nil {
		t.Fatal("zero interval accepted")
	}
}

func TestLoadAliases(t *testing.T) {
	t.Setenv("AGENT_HMAC_KEY_FILE", "")
	t.Setenv("HMAC_SECRET_KEY", "0123456789abcdef0123456789abcdef")
	t.Setenv("BACKEND_TELEMETRY_URL", "https://telemetry.example/ingest")
	t.Setenv("AGENT_ENDPOINT", "https://legacy.example/ingest")
	cfg, err := Load()
	if err != nil {
		t.Fatal(err)
	}
	if cfg.BackendURL != "https://telemetry.example/ingest" || len(cfg.HMACKey) != 32 {
		t.Fatal("new environment aliases not loaded")
	}
}

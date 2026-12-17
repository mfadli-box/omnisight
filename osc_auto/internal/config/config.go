package config

import (
	"fmt"
	"os"
	"runtime"
	"strconv"
	"time"

	"github.com/spf13/viper"

	"omnisight/osc_auto/internal/security"
)

type Config struct {
	AgentID    string
	BackendURL string
	BackupURL  string
	HMACKey    []byte
	Interval   time.Duration
	DiskPath   string
	HealthFile string
}

func Load() (Config, error) {
	env := viper.New()
	env.AutomaticEnv()
	env.SetDefault("AGENT_HMAC_KEY_FILE", "/run/secrets/hmac_key")
	env.SetDefault("AGENT_INTERVAL_SECONDS", "10")
	diskPath := "/"
	if runtime.GOOS == "windows" {
		diskPath = `C:\`
	}
	env.SetDefault("AGENT_DISK_PATH", diskPath)

	raw := env.GetString("AGENT_INTERVAL_SECONDS")
	seconds, err := strconv.Atoi(raw)
	if err != nil || seconds < 1 || seconds > 86400 {
		return Config{}, fmt.Errorf("AGENT_INTERVAL_SECONDS must be between 1 and 86400")
	}
	var key []byte
	if keyFile, explicitlySet := os.LookupEnv("AGENT_HMAC_KEY_FILE"); (!explicitlySet || keyFile == "") && env.GetString("HMAC_SECRET_KEY") != "" {
		key = []byte(env.GetString("HMAC_SECRET_KEY"))
		if len(key) < 32 || len(key) > 4096 {
			return Config{}, fmt.Errorf("invalid HMAC key length")
		}
	} else {
		key, err = security.ReadKey(env.GetString("AGENT_HMAC_KEY_FILE"))
		if err != nil {
			return Config{}, fmt.Errorf("read HMAC key: %w", err)
		}
	}
	endpoint := env.GetString("BACKEND_TELEMETRY_URL")
	if endpoint == "" {
		endpoint = env.GetString("AGENT_ENDPOINT")
	}
	return Config{AgentID: env.GetString("AGENT_ID"), BackendURL: endpoint, BackupURL: env.GetString("BACKEND_TELEMETRY_BACKUP_URL"), HMACKey: key, Interval: time.Duration(seconds) * time.Second, DiskPath: env.GetString("AGENT_DISK_PATH"), HealthFile: env.GetString("AGENT_HEALTH_FILE")}, nil
}

package main

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"os"
	"os/signal"
	"runtime"
	"strconv"
	"syscall"
	"time"

	"omnisight/osc_auto/internal/collector"
	"omnisight/osc_auto/internal/security"
	"omnisight/osc_auto/internal/transport"
)

func main() {
	if len(os.Args) == 2 && os.Args[1] == "healthcheck" {
		sample, err := os.Stat(os.Getenv("AGENT_HEALTH_FILE"))
		if err != nil || time.Since(sample.ModTime()) > 150*time.Second {
			os.Exit(1)
		}
		return
	}
	if err := run(); err != nil {
		log.Fatal(err)
	}
}

func run() error {
	endpoint := os.Getenv("AGENT_ENDPOINT")
	agentID := os.Getenv("AGENT_ID")
	keyPath := os.Getenv("AGENT_HMAC_KEY_FILE")
	if keyPath == "" {
		keyPath = "/run/secrets/hmac_key"
	}
	key, err := security.ReadKey(keyPath)
	if err != nil {
		return fmt.Errorf("read HMAC key: %w", err)
	}
	defer func() {
		for i := range key {
			key[i] = 0
		}
	}()
	client, err := transport.New(endpoint, agentID, key)
	if err != nil {
		return err
	}
	interval := 60 * time.Second
	if raw := os.Getenv("AGENT_INTERVAL_SECONDS"); raw != "" {
		n, err := strconv.Atoi(raw)
		if err != nil || n < 15 || n > 86400 {
			return fmt.Errorf("AGENT_INTERVAL_SECONDS must be between 15 and 86400")
		}
		interval = time.Duration(n) * time.Second
	}
	diskPath := os.Getenv("AGENT_DISK_PATH")
	if diskPath == "" {
		if runtime.GOOS == "windows" {
			diskPath = `C:\`
		} else {
			diskPath = "/"
		}
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	healthFile := os.Getenv("AGENT_HEALTH_FILE")
	ticker := time.NewTicker(interval)
	defer ticker.Stop()
	for {
		cycle, cancel := context.WithTimeout(ctx, 45*time.Second)
		metrics, err := collector.Collect(cycle, agentID, diskPath)
		if err == nil {
			var body []byte
			body, err = json.Marshal(metrics)
			if err == nil {
				err = client.Send(cycle, body)
				if err == nil && healthFile != "" {
					err = os.WriteFile(healthFile, nil, 0600)
				}
			}
		}
		cancel()
		if err != nil && ctx.Err() == nil {
			log.Printf("telemetry cycle failed: %v", err)
		}
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
		}
	}
}

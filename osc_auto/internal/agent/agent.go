package agent

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"os"
	"runtime"
	"time"

	"go.uber.org/zap"

	"omnisight/osc_auto/internal/collector"
	"omnisight/osc_auto/internal/config"
	"omnisight/osc_auto/internal/maintenance"
	"omnisight/osc_auto/internal/service"
	"omnisight/osc_auto/internal/telemetry"
	"omnisight/osc_auto/internal/transport"
)

func checkHealth(path string, now time.Time) error {
	sample, err := os.Stat(path)
	if err != nil || !sample.Mode().IsRegular() {
		return errors.New("telemetry success marker unavailable")
	}
	age := now.Sub(sample.ModTime())
	if age < 0 || age > 150*time.Second {
		return fmt.Errorf("last successful telemetry delivery outside health window (age %s)", age.Round(time.Second))
	}
	return nil
}

func reportUninstall() error {
	cfg, err := config.Load()
	if err != nil {
		return err
	}
	defer clear(cfg.HMACKey)
	client, err := transport.NewWithBackup(cfg.BackendURL, cfg.BackupURL, cfg.AgentID, cfg.HMACKey)
	if err != nil {
		return err
	}
	defer client.HTTP.CloseIdleConnections()
	ctx, cancel := context.WithTimeout(context.Background(), 22*time.Second)
	defer cancel()
	return client.ReportUninstall(ctx, os.Getenv("AGENT_DEPLOYMENT"))
}

func Main() {
	if len(os.Args) == 2 && os.Args[1] == "--diagnose" {
		fmt.Println("NorthAxisAgent", transport.Version, "· pemeriksaan HTTPS tanpa pengiriman metrik")
		if !transport.Diagnose(context.Background(), os.Stdout, os.Getenv("BACKEND_TELEMETRY_URL"), os.Getenv("BACKEND_TELEMETRY_BACKUP_URL")) {
			os.Exit(1)
		}
		return
	}
	if len(os.Args) == 2 && os.Args[1] == "--version" {
		fmt.Println(transport.Version)
		return
	}
	if len(os.Args) == 2 && os.Args[1] == "--report-uninstall" {
		if reportUninstall() != nil {
			fmt.Fprintln(os.Stderr, "uninstall notification failed")
			os.Exit(1)
		}
		return
	}
	if len(os.Args) == 2 && os.Args[1] == "healthcheck" {
		path := os.Getenv("AGENT_HEALTH_FILE")
		if path == "" && runtime.GOOS == "linux" {
			path = "/run/osc-agent/health"
		}
		if err := checkHealth(path, time.Now()); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
		return
	}
	adapter := service.New()
	if len(os.Args) > 1 {
		if len(os.Args) != 2 {
			fmt.Fprintln(os.Stderr, "usage: agent [--version|--diagnose|--install|--uninstall|--start|--restart|--stop|--status]")
			os.Exit(2)
		}
		action := os.Args[1]
		if action != "--install" && action != "--uninstall" && action != "--start" && action != "--restart" && action != "--stop" && action != "--status" {
			fmt.Fprintln(os.Stderr, "unknown service action")
			os.Exit(2)
		}
		if err := adapter.Control(action[2:]); err != nil {
			fmt.Fprintln(os.Stderr, "service operation failed:", err)
			os.Exit(1)
		}
		return
	}
	if err := adapter.Run(run); err != nil {
		fmt.Fprintln(os.Stderr, "agent startup failed:", err)
		os.Exit(1)
	}
}

func Run(ctx context.Context) error { return run(ctx, func() {}) }

func run(ctx context.Context, ready func()) error {
	logger, err := zap.NewProduction()
	if err != nil {
		return err
	}
	defer func() { _ = logger.Sync() }()
	cfg, err := config.Load()
	if err != nil {
		return err
	}
	defer func() {
		for i := range cfg.HMACKey {
			cfg.HMACKey[i] = 0
		}
	}()
	client, err := transport.NewWithBackup(cfg.BackendURL, cfg.BackupURL, cfg.AgentID, cfg.HMACKey)
	if err != nil {
		return err
	}
	defer client.HTTP.CloseIdleConnections()
	client.RuntimeMode = service.RuntimeMode()
	if client.RuntimeMode == "windows_service" || client.RuntimeMode == "systemd" {
		client.Deployment = os.Getenv("AGENT_DEPLOYMENT")
	}
	if dir := os.Getenv("AGENT_BUFFER_DIR"); dir != "" {
		if err := client.EnableBuffer(dir); err != nil {
			return fmt.Errorf("initialize telemetry buffer: %w", err)
		}
	}
	if path := os.Getenv("MAINTENANCE_PASSWORD_FILE"); path != "" {
		scheduler, err := maintenance.New(path, os.Getenv("MAINTENANCE_DB_HOST"))
		if err != nil {
			return err
		}
		go scheduler.Run(ctx)
	}
	if allowlist := os.Getenv("AGENT_PROBE_ALLOWLIST"); allowlist != "" {
		engine, err := telemetry.New(client, allowlist, os.Getenv("AGENT_PROBE_DNS_SERVER"), slog.Default())
		if err != nil {
			return err
		}
		probeCtx, stop := context.WithCancel(ctx)
		done := make(chan struct{})
		go func() {
			defer close(done)
			engine.Run(probeCtx)
		}()
		defer func() {
			stop()
			<-done
		}()
	}
	wroteHealth := false
	defer func() {
		if wroteHealth {
			_ = os.Remove(cfg.HealthFile)
		}
	}()
	ready()
	ticker := time.NewTicker(cfg.Interval)
	defer ticker.Stop()
	for {
		if ctx.Err() != nil {
			return nil
		}
		cycle, cancel := context.WithTimeout(context.WithoutCancel(ctx), 45*time.Second)
		stopDrain := context.AfterFunc(ctx, func() {
			timer := time.NewTimer(4 * time.Second)
			defer timer.Stop()
			select {
			case <-timer.C:
				cancel()
			case <-cycle.Done():
			}
		})
		metrics, cycleErr := collector.Collect(cycle, cfg.AgentID, cfg.DiskPath)
		if cycleErr == nil {
			logger.Info("system metrics collected", zap.Any("metrics", metrics))
			if ctx.Err() == nil {
				cycleErr = client.SendTelemetry(cycle, metrics)
				if cycleErr == nil && cfg.HealthFile != "" {
					cycleErr = os.WriteFile(cfg.HealthFile, nil, 0600)
					if cycleErr == nil {
						wroteHealth = true
					}
				}
			}
		}
		cancel()
		stopDrain()
		if cycleErr != nil && !errors.Is(cycleErr, context.Canceled) && ctx.Err() == nil {
			logger.Error("telemetry cycle failed", zap.Error(cycleErr))
		}
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
		}
	}
}

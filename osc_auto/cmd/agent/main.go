package main

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"os"
	"os/signal"
	"strings"
	"time"

	"omnisight/osc_auto/internal/asset"
	"omnisight/osc_auto/internal/config"
	"omnisight/osc_auto/internal/dcim"
	"omnisight/osc_auto/internal/docker"
	"omnisight/osc_auto/internal/fim"
	"omnisight/osc_auto/internal/ipam"
	"omnisight/osc_auto/internal/logrotator"
	"omnisight/osc_auto/internal/nginx"
	"omnisight/osc_auto/internal/pam"
	"omnisight/osc_auto/internal/probe"
	"omnisight/osc_auto/internal/store"
	"omnisight/osc_auto/internal/terminal"
	"omnisight/osc_auto/internal/worklog"
	"omnisight/osc_auto/src/collector"
)

func run(ctx context.Context) error {
	endpoint := os.Getenv("OMNISIGHT_TELEMETRY_URL")
	if endpoint == "" {
		return fmt.Errorf("OMNISIGHT_TELEMETRY_URL is required")
	}
	tenantEndpoint := os.Getenv("OMNISIGHT_TENANT_CONFIG_URL")
	if tenantEndpoint == "" {
		return fmt.Errorf("OMNISIGHT_TENANT_CONFIG_URL is required")
	}
	identityCtx, cancel := context.WithTimeout(ctx, 10*time.Second)
	identity, err := resolveIdentity(identityCtx)
	cancel()
	if err != nil {
		return fmt.Errorf("resolve agent identity: %w", err)
	}
	poller := &config.Poller{Endpoint: tenantEndpoint, AgentID: identity.AgentID, Token: identity.AgentToken}
	go poller.Run(ctx, func(err error) { log.Printf("tenant context refresh failed: %v", err) })
	if workLogEndpoint := os.Getenv("OMNISIGHT_WORKLOG_URL"); workLogEndpoint != "" {
		workLogDir := os.Getenv("OMNISIGHT_WORKLOG_DIR")
		if workLogDir == "" {
			workLogDir = "osc_note"
		}
		workLogs := &worklog.Collector{Directory: workLogDir, Endpoint: workLogEndpoint,
			AgentID: identity.AgentID, Token: identity.AgentToken}
		go workLogs.Run(ctx, func(err error) { log.Printf("work log cycle failed: %v", err) })
	}
	sender := collector.Sender{Endpoint: endpoint, AgentID: identity.AgentID, Secret: []byte(identity.AgentToken), Tenant: poller}
	metricCollector := &collector.Collector{}
	if targetFile := os.Getenv("OMNISIGHT_PROBE_TARGETS_FILE"); targetFile != "" {
		worker := probe.Worker{TargetsFile: targetFile, ReportURL: os.Getenv("OMNISIGHT_PROBE_REPORT_URL"),
			AgentID: identity.AgentID, Secret: []byte(identity.AgentToken)}
		go worker.Run(ctx, func(err error) { log.Printf("probe cycle failed: %v", err) })
	}
	if targetFile := os.Getenv("OMNISIGHT_STORE_TARGETS_FILE"); targetFile != "" {
		worker := store.Worker{TargetsFile: targetFile, ReportURL: os.Getenv("OMNISIGHT_STORE_REPORT_URL"),
			AgentID: identity.AgentID, Secret: []byte(identity.AgentToken)}
		go worker.Run(ctx, func(err error) { log.Printf("store equipment cycle failed: %v", err) })
	}
	if inventoryFile := os.Getenv("OMNISIGHT_IPAM_INVENTORY_FILE"); inventoryFile != "" {
		worker := ipam.Worker{InventoryFile: inventoryFile, ReportURL: os.Getenv("OMNISIGHT_IPAM_REPORT_URL"),
			AgentID: identity.AgentID, Secret: []byte(identity.AgentToken), Source: ipam.KernelSource{}}
		go worker.Run(ctx, func(err error) { log.Printf("IPAM discovery cycle failed: %v", err) })
	}
	if jobsURL := os.Getenv("OMNISIGHT_NGINX_JOBS_URL"); jobsURL != "" {
		worker := &nginx.Worker{JobsURL: jobsURL, ReportURL: os.Getenv("OMNISIGHT_NGINX_REPORT_URL"),
			AgentID: identity.AgentID, Token: identity.AgentToken,
			Syncer: &nginx.Syncer{Directory: os.Getenv("OMNISIGHT_NGINX_CONFIG_DIR"),
				EnabledDirectory: os.Getenv("OMNISIGHT_NGINX_ENABLED_DIR"), Binary: os.Getenv("OMNISIGHT_NGINX_BINARY")}}
		go worker.Run(ctx, func(err error) { log.Printf("nginx sync cycle failed: %v", err) })
	}
	if relayURL := os.Getenv("OMNISIGHT_TERMINAL_RELAY_URL"); relayURL != "" {
		relay := &terminal.Relay{Endpoint: relayURL, AgentID: identity.AgentID, Token: identity.AgentToken}
		go func() {
			if err := relay.Run(ctx, func(err error) { log.Printf("terminal relay: %v", err) }); err != nil {
				log.Printf("terminal relay stopped: %v", err)
			}
		}()
	}
	if pamURL := os.Getenv("OMNISIGHT_PAM_TUNNEL_URL"); pamURL != "" {
		targets := map[string]string{}
		if target := os.Getenv("OMNISIGHT_PAM_SSH_TARGET"); target != "" {
			targets["SSH"] = target
		}
		if target := os.Getenv("OMNISIGHT_PAM_RDP_TARGET"); target != "" {
			targets["RDP"] = target
		}
		tunnel := &pam.Tunnel{Endpoint: pamURL, AgentID: identity.AgentID, Token: identity.AgentToken, Targets: targets}
		go func() {
			if err := tunnel.Run(ctx, func(err error) { log.Printf("PAM tunnel: %v", err) }); err != nil {
				log.Printf("PAM tunnel stopped: %v", err)
			}
		}()
	}
	if incidentURL := os.Getenv("OMNISIGHT_DOCKER_INCIDENT_URL"); incidentURL != "" {
		monitor := &docker.Monitor{AgentID: identity.AgentID, Secret: []byte(identity.AgentToken),
			IncidentURL: incidentURL, MetricsURL: os.Getenv("OMNISIGHT_DOCKER_METRICS_URL"),
			CompanyID: os.Getenv("OMNISIGHT_DOCKER_COMPANY_ID")}
		go func() {
			if err := monitor.Run(ctx, func(err error) { log.Printf("Docker monitor: %v", err) }); err != nil {
				log.Printf("Docker monitor stopped: %v", err)
			}
		}()
	}
	if telemetryURL := os.Getenv("OMNISIGHT_DCIM_TELEMETRY_URL"); telemetryURL != "" {
		var source dcim.Source = dcim.IPMI{}
		if bmcURL := os.Getenv("OMNISIGHT_OPENBMC_URL"); bmcURL != "" {
			source = dcim.OpenBMC{BaseURL: bmcURL, ChassisID: os.Getenv("OMNISIGHT_OPENBMC_CHASSIS_ID"), Username: os.Getenv("OMNISIGHT_OPENBMC_USERNAME"), Password: os.Getenv("OMNISIGHT_OPENBMC_PASSWORD")}
		}
		worker := &dcim.Worker{Source: source, TelemetryURL: telemetryURL,
			AlertURL: os.Getenv("OMNISIGHT_DCIM_ALERT_URL"), AgentID: identity.AgentID,
			Secret: []byte(identity.AgentToken)}
		go worker.Run(ctx, func(err error) { log.Printf("DCIM sensor cycle failed: %v", err) })
	}
	if siemURL := os.Getenv("OMNISIGHT_SIEM_INGEST_URL"); siemURL != "" {
		watcher := &fim.Watcher{Endpoint: siemURL, AgentID: identity.AgentID,
			Token: os.Getenv("OMNISIGHT_SIEM_TOKEN")}
		if paths := os.Getenv("OMNISIGHT_FIM_PATHS"); paths != "" {
			watcher.Paths = strings.Split(paths, string(os.PathListSeparator))
		}
		go func() {
			if err := watcher.Run(ctx, func(err error) { log.Printf("FIM audit: %v", err) }); err != nil {
				log.Printf("FIM watcher stopped: %v", err)
			}
		}()
	}
	collectAndSend := func() {
		requestCtx, cancel := context.WithTimeout(ctx, 10*time.Second)
		defer cancel()
		metrics, err := metricCollector.Collect(requestCtx, os.Getenv("OMNISIGHT_DISK_PATH"))
		if err == nil {
			err = sender.Send(requestCtx, metrics)
		}
		if err != nil {
			if ctx.Err() == nil {
				log.Printf("telemetry cycle failed: %v", err)
			}
			return
		}
		if path := os.Getenv("OMNISIGHT_HEARTBEAT_FILE"); path != "" {
			if err := os.WriteFile(path, nil, 0600); err != nil {
				log.Printf("unable to update agent health timestamp")
			}
		}
	}
	collectAndSend()
	ticker := time.NewTicker(10 * time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			collectAndSend()
		}
	}
}

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	defer stop()
	if len(os.Args) == 2 && os.Args[1] == "--audit-assets" {
		auditCtx, cancel := context.WithTimeout(ctx, 30*time.Second)
		defer cancel()
		inventory, err := asset.Audit(auditCtx)
		if err != nil {
			log.Printf("asset audit failed: %v", err)
			os.Exit(1)
		}
		if err := json.NewEncoder(os.Stdout).Encode(inventory); err != nil {
			log.Printf("asset audit output failed: %v", err)
			os.Exit(1)
		}
		return
	}
	if len(os.Args) == 2 && os.Args[1] == "--rotate-logs" {
		if err := logrotator.Run(ctx); err != nil {
			log.Printf("log rotation failed: %v", err)
			os.Exit(1)
		}
		return
	}
	if err := runService(ctx); err != nil {
		log.Printf("agent stopped: %v", err)
		os.Exit(1)
	}
}

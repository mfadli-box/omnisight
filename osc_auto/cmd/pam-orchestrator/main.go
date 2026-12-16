//go:build linux

package main

import (
	"context"
	"encoding/json"
	"log"
	"os"
	"os/signal"
	"syscall"

	"omnisight/osc_auto/internal/container"
)

func main() {
	file, err := os.Open(os.Getenv("PAM_ORCHESTRATOR_CONFIG_FILE"))
	if err != nil {
		log.Fatal("PM01 orchestrator configuration unavailable")
	}
	decoder := json.NewDecoder(file)
	decoder.DisallowUnknownFields()
	var config container.Config
	err = decoder.Decode(&config)
	file.Close()
	if err != nil {
		log.Fatal("invalid PM01 orchestrator configuration")
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	if err := container.Run(ctx, config); err != nil {
		log.Fatal(err)
	}
}

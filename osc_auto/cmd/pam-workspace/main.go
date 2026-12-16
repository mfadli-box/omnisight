//go:build linux

package main

import (
	"log"

	"omnisight/osc_auto/internal/container"
)

func main() {
	if err := container.RunWorkspace(); err != nil {
		log.Fatal("PM01 workspace ended with an error")
	}
}

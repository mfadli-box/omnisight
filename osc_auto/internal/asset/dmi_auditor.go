package asset

import (
	"context"
	"strings"
)

// Inventory is a snapshot of locally observable hardware and software.
// Unavailable lists fields that could not be read with the current privileges.
type Inventory struct {
	MotherboardSerial string       `json:"motherboard_serial,omitempty"`
	BIOSVersion       string       `json:"bios_version,omitempty"`
	MemorySlots       []MemorySlot `json:"memory_slots,omitempty"`
	Disks             []Disk       `json:"disks,omitempty"`
	Software          []Software   `json:"software,omitempty"`
	OSLicense         License      `json:"os_license"`
	Unavailable       []string     `json:"unavailable,omitempty"`
}

type MemorySlot struct {
	Locator      string `json:"locator,omitempty"`
	SizeMB       uint32 `json:"size_mb,omitempty"`
	Manufacturer string `json:"manufacturer,omitempty"`
	Serial       string `json:"serial,omitempty"`
}

type Disk struct {
	Name   string `json:"name"`
	Model  string `json:"model,omitempty"`
	Serial string `json:"serial,omitempty"`
}

type Software struct {
	Name    string `json:"name"`
	Version string `json:"version,omitempty"`
}

type License struct {
	Status     string `json:"status"`
	PartialKey string `json:"partial_key,omitempty"`
}

// Audit uses only fixed local data sources and commands. The caller controls
// its deadline with ctx; no received data is interpreted as a command.
func Audit(ctx context.Context) (Inventory, error) {
	return auditPlatform(ctx)
}

func validSerial(value string) string {
	value = strings.TrimSpace(strings.Trim(value, "\x00"))
	switch strings.ToLower(value) {
	case "", "none", "unknown", "not specified", "to be filled by o.e.m.", "default string", "system serial number", "123456789":
		return ""
	}
	return value
}

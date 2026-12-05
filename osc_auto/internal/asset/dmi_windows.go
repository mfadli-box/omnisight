//go:build windows

package asset

import (
	"context"
	"encoding/json"
	"errors"
	"os/exec"
	"strings"
)

// The script is fixed in the binary. It reads local CIM and uninstall registry
// entries; no untrusted text is interpolated into PowerShell commands.
const inventoryScript = `$ErrorActionPreference = 'Stop'
$board = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
$bios = Get-CimInstance Win32_BIOS | Select-Object -First 1
$memory = @(Get-CimInstance Win32_PhysicalMemory | ForEach-Object { @{ locator = [string]$_.DeviceLocator; size_mb = [uint32]($_.Capacity / 1MB); manufacturer = [string]$_.Manufacturer; serial = [string]$_.SerialNumber } })
$disks = @(Get-CimInstance Win32_DiskDrive | ForEach-Object { @{ name = [string]$_.DeviceID; model = [string]$_.Model; serial = [string]$_.SerialNumber } })
$software = @(Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName } | ForEach-Object { @{ name = [string]$_.DisplayName; version = [string]$_.DisplayVersion } })
$license = Get-CimInstance SoftwareLicensingProduct | Where-Object { $_.PartialProductKey -and $_.Name -like 'Windows*' } | Select-Object -First 1
$status = 'unavailable'
$partial = ''
if ($license) { $status = if ($license.LicenseStatus -eq 1) { 'licensed' } else { 'unlicensed' }; $partial = [string]$license.PartialProductKey }
@{ motherboard_serial = [string]$board.SerialNumber; bios_version = [string]$bios.SMBIOSBIOSVersion; memory_slots = $memory; disks = $disks; software = $software; os_license = @{ status = $status; partial_key = $partial } } | ConvertTo-Json -Depth 5 -Compress`

func auditPlatform(ctx context.Context) (Inventory, error) {
	if err := ctx.Err(); err != nil {
		return Inventory{}, err
	}
	output, err := exec.CommandContext(ctx, "powershell.exe", "-NoProfile", "-NonInteractive", "-Command", inventoryScript).Output()
	if err != nil {
		return Inventory{}, errors.New("Windows inventory query failed")
	}
	if len(output) > 8<<20 {
		return Inventory{}, errors.New("Windows inventory exceeds size limit")
	}
	var result Inventory
	if err := json.Unmarshal(output, &result); err != nil {
		return Inventory{}, errors.New("invalid Windows inventory response")
	}
	result.MotherboardSerial = validSerial(result.MotherboardSerial)
	for i := range result.MemorySlots {
		result.MemorySlots[i].Serial = validSerial(result.MemorySlots[i].Serial)
	}
	for i := range result.Disks {
		result.Disks[i].Serial = validSerial(result.Disks[i].Serial)
	}
	result.OSLicense.PartialKey = strings.TrimSpace(result.OSLicense.PartialKey)
	return result, nil
}

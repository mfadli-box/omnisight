//go:build linux

package asset

import (
	"context"
	"encoding/binary"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strings"
)

const dmiRoot = "/sys/class/dmi/id"
const blockRoot = "/sys/block"

func auditPlatform(ctx context.Context) (Inventory, error) {
	if err := ctx.Err(); err != nil {
		return Inventory{}, err
	}
	result := Inventory{OSLicense: License{Status: "not_applicable"}}
	if value, err := os.ReadFile(filepath.Join(dmiRoot, "board_serial")); err == nil {
		result.MotherboardSerial = validSerial(string(value))
	} else {
		result.Unavailable = append(result.Unavailable, "motherboard_serial")
	}
	if value, err := os.ReadFile(filepath.Join(dmiRoot, "bios_version")); err == nil {
		result.BIOSVersion = strings.TrimSpace(string(value))
	} else {
		result.Unavailable = append(result.Unavailable, "bios_version")
	}
	if raw, err := os.ReadFile("/sys/firmware/dmi/tables/DMI"); err == nil {
		result.MemorySlots = parseMemorySlots(raw)
	} else {
		result.Unavailable = append(result.Unavailable, "memory_slots")
	}
	entries, err := os.ReadDir(blockRoot)
	if err != nil {
		result.Unavailable = append(result.Unavailable, "disks")
	} else {
		for _, entry := range entries {
			name := entry.Name()
			if strings.HasPrefix(name, "loop") || strings.HasPrefix(name, "ram") || strings.HasPrefix(name, "dm-") {
				continue
			}
			disk := Disk{Name: name}
			if value, err := os.ReadFile(filepath.Join(blockRoot, name, "device/model")); err == nil {
				disk.Model = strings.TrimSpace(string(value))
			}
			if value, err := os.ReadFile(filepath.Join(blockRoot, name, "device/serial")); err == nil {
				disk.Serial = validSerial(string(value))
			}
			result.Disks = append(result.Disks, disk)
		}
	}
	result.Software, err = linuxPackages(ctx)
	if err != nil {
		if ctx.Err() != nil {
			return Inventory{}, ctx.Err()
		}
		result.Unavailable = append(result.Unavailable, "software")
	}
	return result, nil
}

// parseMemorySlots parses SMBIOS type 17 records without executing dmidecode.
// The DMI table may be unreadable by an unprivileged service; that is reported.
func parseMemorySlots(data []byte) []MemorySlot {
	var slots []MemorySlot
	for offset := 0; offset+4 <= len(data); {
		length := int(data[offset+1])
		if length < 4 || offset+length > len(data) {
			break
		}
		end := offset + length
		for end+1 < len(data) && (data[end] != 0 || data[end+1] != 0) {
			end++
		}
		if end+1 >= len(data) {
			break
		}
		stringsArea := data[offset+length : end+2]
		if data[offset] == 17 && length >= 0x1b {
			field := data[offset : offset+length]
			slot := MemorySlot{Locator: dmiString(stringsArea, field[0x10]), Manufacturer: dmiString(stringsArea, field[0x17]), Serial: validSerial(dmiString(stringsArea, field[0x18]))}
			size := binary.LittleEndian.Uint16(field[0x0c:0x0e])
			if size != 0 && size != 0xffff && size != 0x7fff {
				if size&0x8000 != 0 {
					slot.SizeMB = uint32(size&0x7fff) / 1024
				} else {
					slot.SizeMB = uint32(size)
				}
			} else if size == 0x7fff && length >= 0x20 {
				slot.SizeMB = binary.LittleEndian.Uint32(field[0x1c:0x20])
			}
			slots = append(slots, slot)
		}
		if data[offset] == 127 {
			break
		}
		offset = end + 2
	}
	return slots
}

func dmiString(area []byte, index byte) string {
	if index == 0 {
		return ""
	}
	start := 0
	for i := byte(1); i <= index && start < len(area); i++ {
		end := start
		for end < len(area) && area[end] != 0 {
			end++
		}
		if i == index {
			return strings.TrimSpace(string(area[start:end]))
		}
		start = end + 1
	}
	return ""
}

func linuxPackages(ctx context.Context) ([]Software, error) {
	commands := [][]string{{"dpkg-query", "-W", "-f=${binary:Package}\t${Version}\n"}, {"rpm", "-qa", "--qf", "%{NAME}\t%{VERSION}-%{RELEASE}\n"}}
	for _, args := range commands {
		if _, err := exec.LookPath(args[0]); err != nil {
			continue
		}
		output, err := exec.CommandContext(ctx, args[0], args[1:]...).Output()
		if err != nil {
			return nil, errors.New("package inventory command failed")
		}
		if len(output) > 8<<20 {
			return nil, errors.New("package inventory exceeds size limit")
		}
		var packages []Software
		for _, line := range strings.Split(string(output), "\n") {
			parts := strings.SplitN(line, "\t", 2)
			if len(parts) == 2 && parts[0] != "" {
				packages = append(packages, Software{Name: parts[0], Version: parts[1]})
			}
		}
		sort.Slice(packages, func(i, j int) bool { return packages[i].Name < packages[j].Name })
		return packages, nil
	}
	return nil, errors.New("no supported package manager")
}

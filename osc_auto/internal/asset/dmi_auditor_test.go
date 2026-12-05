//go:build linux

package asset

import "testing"

func TestParseMemorySlots(t *testing.T) {
	record := make([]byte, 0x20)
	record[0], record[1] = 17, 0x20
	record[0x0c], record[0x0d] = 0, 16 // 4096 MB
	record[0x10], record[0x17], record[0x18] = 1, 2, 3
	record = append(record, []byte("DIMM_A\x00Acme\x00ABC123\x00\x00")...)
	slots := parseMemorySlots(record)
	if len(slots) != 1 || slots[0].Locator != "DIMM_A" || slots[0].SizeMB != 4096 || slots[0].Serial != "ABC123" {
		t.Fatalf("unexpected slots: %+v", slots)
	}
}

func TestValidSerialRejectsPlaceholders(t *testing.T) {
	if validSerial(" To Be Filled By O.E.M. ") != "" {
		t.Fatal("placeholder accepted")
	}
	if validSerial(" REAL-42\n") != "REAL-42" {
		t.Fatal("valid serial modified")
	}
}

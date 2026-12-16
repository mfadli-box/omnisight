package telemetry

import (
	"context"
	"encoding/binary"
	"net/netip"
	"syscall"
	"time"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	ipHelper   = windows.NewLazySystemDLL("iphlpapi.dll")
	createIPv4 = ipHelper.NewProc("IcmpCreateFile")
	createIPv6 = ipHelper.NewProc("Icmp6CreateFile")
	closeICMP  = ipHelper.NewProc("IcmpCloseHandle")
	sendIPv4   = ipHelper.NewProc("IcmpSendEcho")
	sendIPv6   = ipHelper.NewProc("Icmp6SendEcho2")
)

type ipv6EchoReply struct {
	port    uint16
	flow    uint32
	address [16]byte
	scope   uint32
	status  uint32
	rtt     uint32
}

func ping(ctx context.Context, ip netip.Addr) bool {
	deadline, _ := ctx.Deadline()
	open := createIPv4
	if ip.Is6() {
		open = createIPv6
	}
	handle, _, _ := open.Call()
	if handle == uintptr(windows.InvalidHandle) {
		return false
	}
	defer closeICMP.Call(handle)
	const requestTimedOut = 11010
	// Keep each synchronous wait short enough for the Windows Service stop deadline.
	for ctx.Err() == nil {
		duration := min(time.Until(deadline), time.Second)
		if duration <= 0 {
			return false
		}
		timeout := uintptr(duration.Milliseconds() + 1)
		switch echoStatus(handle, timeout, ip) {
		case 0:
			return true
		case requestTimedOut:
			continue
		default:
			return false
		}
	}
	return false
}

func echoStatus(handle, timeout uintptr, ip netip.Addr) uint32 {
	// Array uint64 keeps the reply buffer aligned for either Win32 reply layout.
	var reply [32]uint64
	var payload [16]byte
	size := unsafe.Sizeof(reply)
	if ip.Is4() {
		address := ip.As4()
		count, _, callErr := sendIPv4.Call(handle, uintptr(binary.LittleEndian.Uint32(address[:])),
			uintptr(unsafe.Pointer(&payload)), uintptr(len(payload)), 0,
			uintptr(unsafe.Pointer(&reply)), size, timeout)
		// Both IPv4 reply layouts start with the address, then IP_STATUS.
		if count > 0 {
			return uint32(reply[0] >> 32)
		}
		return echoError(callErr)
	}
	source := windows.RawSockaddrInet6{Family: windows.AF_INET6}
	destination := windows.RawSockaddrInet6{Family: windows.AF_INET6, Addr: ip.As16()}
	count, _, callErr := sendIPv6.Call(handle, 0, 0, 0, uintptr(unsafe.Pointer(&source)),
		uintptr(unsafe.Pointer(&destination)), uintptr(unsafe.Pointer(&payload)),
		uintptr(len(payload)), 0, uintptr(unsafe.Pointer(&reply)), size, timeout)
	if count > 0 {
		return (*ipv6EchoReply)(unsafe.Pointer(&reply)).status
	}
	return echoError(callErr)
}

func echoError(err error) uint32 {
	if code, ok := err.(syscall.Errno); ok && code != 0 {
		return uint32(code)
	}
	return ^uint32(0)
}

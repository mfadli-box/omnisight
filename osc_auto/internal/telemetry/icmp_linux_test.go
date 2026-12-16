package telemetry

import (
	"context"
	"net/netip"
	"testing"
	"time"

	"golang.org/x/net/icmp"
)

func TestICMPLoopback(t *testing.T) {
	connection, err := icmp.ListenPacket("udp4", "0.0.0.0")
	if err != nil {
		t.Skipf("ping sockets unavailable: %v", err)
	}
	_ = connection.Close()
	ctx, cancel := context.WithTimeout(context.Background(), time.Second)
	defer cancel()
	if !ping(ctx, netip.MustParseAddr("127.0.0.1")) {
		t.Fatal("expected an ICMP echo reply on loopback")
	}
}

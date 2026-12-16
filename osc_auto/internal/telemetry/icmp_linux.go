package telemetry

import (
	"bytes"
	"context"
	"crypto/rand"
	"net"
	"net/netip"
	"time"

	"golang.org/x/net/icmp"
	"golang.org/x/net/ipv4"
	"golang.org/x/net/ipv6"
)

func ping(ctx context.Context, ip netip.Addr) bool {
	network, listen, protocol := "udp4", "0.0.0.0", 1
	var requestType, replyType icmp.Type = ipv4.ICMPTypeEcho, ipv4.ICMPTypeEchoReply
	if ip.Is6() {
		network, listen, protocol = "udp6", "::", 58
		requestType, replyType = ipv6.ICMPTypeEchoRequest, ipv6.ICMPTypeEchoReply
	}
	connection, err := icmp.ListenPacket(network, listen)
	if err != nil {
		return false
	}
	defer connection.Close()
	deadline, _ := ctx.Deadline()
	if err := connection.SetDeadline(deadline); err != nil {
		return false
	}
	stop := context.AfterFunc(ctx, func() { _ = connection.SetDeadline(time.Now()) })
	defer stop()

	var payload [16]byte
	_, _ = rand.Read(payload[:])
	request := icmp.Message{Type: requestType, Body: &icmp.Echo{Seq: 1, Data: payload[:]}}
	packet, err := request.Marshal(nil)
	if err != nil {
		return false
	}
	if _, err := connection.WriteTo(packet, &net.UDPAddr{IP: ip.AsSlice(), Zone: ip.Zone()}); err != nil {
		return false
	}

	var response [128]byte
	for ctx.Err() == nil {
		n, peer, err := connection.ReadFrom(response[:])
		if err != nil {
			return false
		}
		source, ok := peer.(*net.UDPAddr)
		if !ok || !source.IP.Equal(ip.AsSlice()) {
			continue
		}
		reply, err := icmp.ParseMessage(protocol, response[:n])
		if err != nil || reply.Type != replyType || reply.Code != 0 {
			continue
		}
		if echo, ok := reply.Body.(*icmp.Echo); ok && echo.Seq == 1 && bytes.Equal(echo.Data, payload[:]) {
			return true
		}
	}
	return false
}

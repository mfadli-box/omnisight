package telemetry

import (
	"context"
	"crypto/rand"
	"encoding/binary"
	"errors"
	"io"
	"net"
	"strings"
	"time"

	"golang.org/x/net/dns/dnsmessage"
)

func resolveDNS(ctx context.Context, resolver, hostname string) bool {
	name, err := dnsmessage.NewName(strings.TrimSuffix(hostname, ".") + ".")
	if err != nil {
		return false
	}
	for _, kind := range []dnsmessage.Type{dnsmessage.TypeA, dnsmessage.TypeAAAA} {
		var id [2]byte
		_, _ = rand.Read(id[:])
		question := dnsmessage.Question{Name: name, Type: kind, Class: dnsmessage.ClassINET}
		query := dnsmessage.Message{
			Header:    dnsmessage.Header{ID: binary.BigEndian.Uint16(id[:]), RecursionDesired: true},
			Questions: []dnsmessage.Question{question},
		}
		request, err := query.Pack()
		if err != nil {
			return false
		}
		response, err := exchangeDNS(ctx, "udp", resolver, request)
		if err != nil || !matchesQuestion(response, query) {
			return false
		}
		if response.Truncated {
			response, err = exchangeDNS(ctx, "tcp", resolver, request)
			if err != nil || !matchesQuestion(response, query) || response.Truncated {
				return false
			}
		}
		if response.RCode != dnsmessage.RCodeSuccess {
			return false
		}
		// Ikuti rantai CNAME pada bagian Answer, lalu cocokkan pemilik record.
		for range min(len(response.Answers), 16) {
			alias := ""
			for _, answer := range response.Answers {
				if answer.Header.Class != dnsmessage.ClassINET ||
					!strings.EqualFold(answer.Header.Name.String(), question.Name.String()) {
					continue
				}
				if answer.Header.Type == kind {
					return true
				}
				if cname, ok := answer.Body.(*dnsmessage.CNAMEResource); ok {
					alias = cname.CNAME.String()
				}
			}
			if alias == "" {
				break
			}
			question.Name, _ = dnsmessage.NewName(alias)
		}
	}
	return false
}

func matchesQuestion(response, query dnsmessage.Message) bool {
	return response.Response && response.ID == query.ID && response.OpCode == 0 &&
		len(response.Questions) == 1 && strings.EqualFold(response.Questions[0].Name.String(), query.Questions[0].Name.String()) &&
		response.Questions[0].Type == query.Questions[0].Type && response.Questions[0].Class == query.Questions[0].Class
}

func exchangeDNS(ctx context.Context, network, resolver string, request []byte) (dnsmessage.Message, error) {
	var message dnsmessage.Message
	connection, err := (&net.Dialer{}).DialContext(ctx, network, resolver)
	if err != nil {
		return message, err
	}
	defer connection.Close()
	deadline, _ := ctx.Deadline()
	if err := connection.SetDeadline(deadline); err != nil {
		return message, err
	}
	stop := context.AfterFunc(ctx, func() { _ = connection.SetDeadline(time.Now()) })
	defer stop()

	var reply []byte
	if network == "tcp" {
		packet := binary.BigEndian.AppendUint16(nil, uint16(len(request)))
		if _, err := connection.Write(append(packet, request...)); err != nil {
			return message, err
		}
		var length [2]byte
		if _, err := io.ReadFull(connection, length[:]); err != nil {
			return message, err
		}
		reply = make([]byte, binary.BigEndian.Uint16(length[:]))
		_, err = io.ReadFull(connection, reply)
	} else {
		if _, err := connection.Write(request); err != nil {
			return message, err
		}
		var packet [512]byte
		var size int
		size, err = connection.Read(packet[:])
		reply = packet[:size]
	}
	if err != nil {
		return message, err
	}
	if len(reply) < 12 {
		return message, errors.New("short DNS response")
	}
	var parser dnsmessage.Parser
	header, err := parser.Start(reply)
	if err != nil {
		return message, err
	}
	if header.Truncated {
		message.Header = header
		message.Questions, err = parser.AllQuestions()
	} else {
		err = message.Unpack(reply)
	}
	return message, err
}

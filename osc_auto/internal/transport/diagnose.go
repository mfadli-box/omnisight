package transport

import (
	"context"
	"crypto/tls"
	"crypto/x509"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"time"
)

// Diagnose checks the configured ingest routes without loading a signing key.
func Diagnose(ctx context.Context, out io.Writer, primary, backup string) bool {
	client, err := NewWithBackup(primary, backup, "diagnostic", nil)
	if err != nil {
		fmt.Fprintln(out, "Konfigurasi endpoint HTTPS tidak valid.")
		return false
	}
	defer client.HTTP.CloseIdleConnections()
	ok := client.checkRoute(ctx, out, "Utama", client.Endpoint)
	if client.secondary != nil {
		ok = client.checkRoute(ctx, out, "Cadangan", client.secondary) && ok
	}
	return ok
}

func routeError(err error) string {
	var dns *net.DNSError
	var unknown x509.UnknownAuthorityError
	var host x509.HostnameError
	var invalid x509.CertificateInvalidError
	var cert *tls.CertificateVerificationError
	var network net.Error
	switch {
	case errors.As(err, &dns):
		return "DNS gagal"
	case errors.As(err, &unknown):
		return "CA tidak dipercaya atau rantai sertifikat tidak lengkap"
	case errors.As(err, &host):
		return "nama atau IP tidak sesuai sertifikat"
	case errors.As(err, &invalid) && invalid.Reason == x509.Expired:
		return "masa berlaku sertifikat atau jam lokal bermasalah"
	case errors.As(err, &cert):
		return "verifikasi sertifikat gagal"
	case errors.As(err, &network) && network.Timeout():
		return "batas waktu koneksi terlampaui"
	default:
		return "koneksi TCP atau TLS gagal"
	}
}

func (c *Client) checkRoute(ctx context.Context, out io.Writer, label string, u *url.URL) bool {
	if u.EscapedPath() != "/api/v1/telemetry/ingest" {
		fmt.Fprintf(out, "%s · path ingest tidak valid\n", label)
		return false
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodHead, u.String(), nil)
	if err != nil {
		return false
	}
	start := time.Now()
	res, err := c.HTTP.Do(req)
	if err != nil {
		fmt.Fprintf(out, "%s · %s\n", label, routeError(err))
		return false
	}
	defer res.Body.Close()
	end := time.Now()
	if res.TLS == nil || len(res.TLS.VerifiedChains) == 0 || len(res.TLS.PeerCertificates) == 0 {
		fmt.Fprintf(out, "%s · TLS belum terverifikasi\n", label)
		return false
	}
	expiry := res.TLS.PeerCertificates[0].NotAfter
	fmt.Fprintf(out, "%s · TLS valid hingga %s · HEAD HTTP %d · %d ms\n", label, expiry.UTC().Format(time.RFC3339), res.StatusCode, end.Sub(start).Milliseconds())
	if expiry.Sub(end) < 30*24*time.Hour {
		fmt.Fprintln(out, "PERHATIAN Sertifikat akan kedaluwarsa dalam 30 hari.")
	}
	if server, err := http.ParseTime(res.Header.Get("Date")); err == nil {
		offset := start.Add(end.Sub(start) / 2).Sub(server).Round(time.Second)
		fmt.Fprintf(out, "Perkiraan jam lokal terhadap respons HTTPS %+d detik\n", int64(offset/time.Second))
		if offset.Abs() >= 10*time.Second {
			fmt.Fprintln(out, "PERHATIAN Periksa sumber waktu agen dan server.")
		}
	} else {
		fmt.Fprintln(out, "Waktu server tidak tersedia.")
	}
	if res.StatusCode == http.StatusMethodNotAllowed {
		fmt.Fprintln(out, "HEAD ditolak (405). HTTPS terjangkau. Penerimaan POST perlu diperiksa melalui status.")
		return true
	}
	if res.StatusCode < 200 || res.StatusCode >= 300 {
		fmt.Fprintln(out, "Periksa respons endpoint. Pengalihan tidak diikuti.")
		return false
	}
	return true
}

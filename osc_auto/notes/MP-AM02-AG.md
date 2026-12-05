# Catatan Kerja AM02 Agent

## Objektif

Mengumpulkan suhu CPU, RPM kipas, dan daya server dari IPMI atau OpenBMC, lalu mengirimkan peringatan saat suhu CPU melebihi 85°C.

## Scope/Keputusan

- `ipmitool` lokal memakai perintah tetap `sensor list` dan `dcmi power reading` tanpa argumen dari backend. Sumber ini dipakai jika `OMNISIGHT_OPENBMC_URL` kosong.
- OpenBMC memakai Redfish melalui HTTPS. `OMNISIGHT_OPENBMC_CHASSIS_ID` memilih chassis dan bernilai `1` jika tidak diisi. Kredensial dibaca dari `OMNISIGHT_OPENBMC_USERNAME` dan `OMNISIGHT_OPENBMC_PASSWORD`; nilainya tidak dicatat ke log.
- Worker aktif saat `OMNISIGHT_DCIM_TELEMETRY_URL` diisi. `OMNISIGHT_DCIM_ALERT_URL` juga wajib diisi. Keduanya menerima HTTP POST dengan `X-Agent-ID` dan `X-Agent-Signature` HMAC memakai token agent. URL backend wajib HTTPS atau HTTP pada `127.0.0.1`.
- Peringatan `CPU_OVERHEAT` dikirim sebelum telemetri pada pembacaan pertama yang melebihi 85°C. Kegagalan pengiriman dicoba lagi pada siklus berikutnya. Peringatan dapat dikirim kembali setelah suhu turun ke 85°C atau kurang.

## Hasil Eksekusi

- Menambah `internal/dcim/ipmi_collector.go`, `worker.go`, dan pengujian parser, Redfish, urutan peringatan, serta retry.
- Menghubungkan worker ke `cmd/agent/main.go` dengan interval pembacaan bawaan 10 detik.
- Endpoint ingest sensor dan peringatan AM02 belum ada pada backend yang tersedia; URL harus diarahkan ke endpoint backend yang mengimplementasikan kontrak payload ini. Uji integrasi langsung dengan backend belum dilakukan.

## Status Verifikasi

- `passed`: `GOCACHE=/tmp/omnisight-am02-go-cache go test ./internal/dcim`.
- `passed`: build `./cmd/agent` untuk Linux dan Windows dengan `GOOS=windows CGO_ENABLED=0`.
- `not run`: pengujian integrasi terhadap IPMI/OpenBMC fisik dan backend AM02.

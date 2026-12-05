# MP-NP02-AG — Penemuan Neighbor IPAM

## Objektif

Membaca tabel ARP/NDP kernel dan mendeteksi alamat IP aktif yang tidak cocok dengan inventaris IPAM.

## Scope/Keputusan

- Worker membaca entri ARP Linux dari `/proc/net/arp` dan NDP melalui `ip -6 neigh show`; pada Windows menggunakan `arp.exe -a` dan `netsh.exe interface ipv6 show neighbors`.
- Pemindaian bersifat pasif terhadap cache neighbor kernel. Worker tidak mengirim probe ke seluruh subnet.
- Inventaris JSON lokal diatur melalui `OMNISIGHT_IPAM_INVENTORY_FILE` sebagai daftar objek `subnet_id`, `cidr`, dan `known_devices` berisi `ip_address` serta `mac_address`. Laporan dikirim ke `OMNISIGHT_IPAM_REPORT_URL` dengan HMAC dari identitas agent.
- Deteksi membedakan `UNKNOWN_IP` dan `MAC_MISMATCH`. Entri NDP yang berstatus `STALE` atau gagal diabaikan.
- Agar membaca neighbor host saat berjalan dalam Docker, agent harus berjalan dalam network namespace host. URL laporan harus HTTPS atau HTTP loopback `127.0.0.1`.

## Hasil Eksekusi

- Menambahkan scanner, worker, dan tes pada `internal/ipam/`, serta aktivasi worker opsional pada `cmd/agent/main.go`.
- Menambahkan `iproute2` ke image agent Linux untuk pembacaan NDP.
- API backend NP02 saat ini belum menyediakan endpoint ingest laporan agent. Worker siap mengirim ke URL terkonfigurasi, tetapi integrasi ujung ke ujung menunggu endpoint tersebut.

## Status Verifikasi

- `passed`: `go test ./internal/ipam` termasuk perbandingan 254 entri `/24` di bawah 5 detik.
- `passed`: `go test ./cmd/agent`.
- `passed`: build agent Linux dan cross-build Windows.
- `passed`: `git diff --check`.
- `not run`: uji integrasi laporan ke API NP02 dan pemindaian kernel host Windows nyata.

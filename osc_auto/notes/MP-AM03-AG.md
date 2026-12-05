# Catatan Kerja 2026-12-05 — MP-AM03-AG

## Objektif

Memeriksa status koneksi POS PC, printer kasir, scanner barcode, serta terminal EDC BCA, Mandiri, dan BRI, lalu melaporkan hasilnya ke AM03.

## Scope/Keputusan

- Agen membaca daftar target dari `OMNISIGHT_STORE_TARGETS_FILE` pada setiap siklus. Berkas berupa larik JSON, maksimum 64 target. Setiap target memuat `target_id`, `store_id`, `equipment_id`, `kind`, `transport`, serta `address` untuk TCP atau `device_path` untuk USB. EDC juga memuat `bank_name`.
- `equipment_id` merujuk `dat_store_pos.id` untuk POS PC, printer, dan scanner; `dat_store_edc.id` untuk EDC. `target_id` membedakan beberapa periferal pada satu slot POS.
- `kind` bernilai `POS_PC`, `PRINTER`, `SCANNER`, atau `EDC`. `transport` bernilai `TCP` untuk alamat IP dan port, atau `USB` untuk path perangkat lokal pada printer dan scanner. Target TCP hanya menerima IP literal.
- TCP memeriksa keberhasilan koneksi ke port yang dikonfigurasi. USB memeriksa keberadaan path perangkat; hasil `ONLINE` pada USB tidak menjamin cetak atau pemindaian berhasil. Koneksi EDC LAN/H2H tidak melakukan transaksi bank; hasilnya hanya menunjukkan port TCP dapat dicapai.
- Siklus berjalan segera lalu tiap 10 detik, dengan batas tiap pemeriksaan 2 detik, maksimum 32 pemeriksaan paralel, dan batas siklus 9 detik. Ini memberi batas deteksi lokal di bawah 30 detik saat proses agen berjalan dan daftar target valid. Pengiriman ke backend tetap bergantung pada ketersediaan jaringan dan endpoint.
- `OMNISIGHT_STORE_REPORT_URL` menerima `POST` JSON dengan `agent_id`, `timestamp`, dan `results`. Setiap hasil memuat `target_id`, `store_id`, `equipment_id`, `kind`, `status` (`ONLINE`/`OFFLINE`), `checked_at`, dan `latency_ms`. Header `X-Agent-ID` dan `X-Agent-Signature` berisi identitas agen serta HMAC-SHA256 atas body JSON. URL wajib HTTPS atau HTTP pada `127.0.0.1`, tanpa query atau kredensial URL.
- Contoh target EDC: `{"target_id":"edc-1","store_id":"<uuid toko>","equipment_id":"<uuid EDC>","kind":"EDC","transport":"TCP","address":"192.0.2.10:443","bank_name":"BCA"}`. IP dan port harus disesuaikan dengan terminal yang dikelola; tidak ada port baku yang diasumsikan.

## Hasil Eksekusi

- Menambah `internal/store/equipment_checker.go` dan `worker.go`, menghubungkan worker ke `cmd/agent/main.go`, serta menambah pengujian koneksi, laporan HMAC, dan penolakan konfigurasi target/URL yang tidak valid.
- Route AM03 backend yang tersedia hanya untuk inventaris dan CRUD. Endpoint ingest status perangkat belum tersedia, sehingga penerimaan dan penyimpanan laporan belum dapat diuji end-to-end. Backend harus memverifikasi identitas agen, HMAC, kesegaran `timestamp`, serta relasi aset terhadap toko sebelum menyimpan status.

## Status Verifikasi

- `passed`: `GOCACHE=/tmp/omnisight-am03-go-cache go test ./...` pada `osc_auto`.
- `passed`: build `./cmd/agent` untuk Linux dan Windows (`GOOS=windows CGO_ENABLED=0`).
- `passed`: `git diff --check`.
- `not run`: uji pada perangkat POS, printer, scanner, dan EDC fisik; uji ingest end-to-end ke backend AM03.

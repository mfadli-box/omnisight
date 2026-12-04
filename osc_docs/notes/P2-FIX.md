# QA Tahap 2

## Objektif

Memverifikasi jalur produk dan memisahkan pengujian yang mengubah data dari deployment bersama.

## Scope/Keputusan

Rangkaian `phase2_docker.py` memakai PostgreSQL, image, kontainer, dan jaringan Docker sementara. Pemeriksaan aktif di deployment memakai akun demo baca-saja. Restart untuk membuktikan event Docker dibatasi ke kontainer demo yang dibuat pada sesi ini.

## Hasil Eksekusi

QA meliputi ingest HMAC, replay, perhitungan laju, probe HTTP/TCP/ICMP, notifikasi TLS, CRUD dan permintaan perpanjangan virtual host, inventaris, terminal simultan, dan audit tersamarkan. Uji Nginx menggunakan image `np01` tanpa akses jaringan.

## Status Verifikasi

- `passed` — Rangkaian Tahap 2 menjalankan 15 kasus. Dua tes lama dengan fixture terpisah dilewati. Kontrak integrasi tetap memeriksa penolakan konfigurasi CT01, empat sesi terminal simultan, serta audit CT02. Prune membebaskan ruang dari image uji berlabel perusahaan dan mempertahankan image uji perusahaan lain.
- `passed` — Sembilan suite regresi Tahap 1 pada PostgreSQL sementara.

- `passed` — Smoke test login, lima halaman modul, probe Rust dan Go berstatus UP, metrik Agent, dan WebSocket log kontainer demo.
- `not run` — Transaksi ACME publik dan pengujian Windows dengan sistem operasi sebenarnya.

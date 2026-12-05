# Catatan QA MP-NP02-QA

## Objektif

Memverifikasi kalkulasi CIDR/INET PostgreSQL, alokasi IP, dan deteksi perangkat asing NP02.

## Scope/Keputusan

Suite `osc_docs/test_flows/NP02-F.py` menjalankan uji agent untuk ARP/NDP, `UNKNOWN_IP`, `MAC_MISMATCH`, laporan HMAC, dan perbandingan 254 neighbor. Kueri CIDR/INET memerlukan `psql` dan `NP02_TEST_DATABASE_URL`. Uji API Rust memerlukan pula `NP02_DISPOSABLE_DATABASE=yes`, database uji sementara dengan seed dan migrasi NP02; uji tersebut menulis data dan tidak membersihkannya. URL diberikan melalui lingkungan dan tidak dicatat. Uji API mencakup batas IPv4/IPv6, gateway, subnet penuh, pelepasan dan klaim ulang, serta dua klaim serentak.

## Hasil Eksekusi

Deteksi dan laporan agent lulus pada sumber neighbor dan penerima HTTP simulasi. Alur agent ke backend belum dapat diuji karena endpoint ingest NP02 belum tersedia. Database uji dan `psql` tidak tersedia pada sesi ini, sehingga kalkulasi PostgreSQL dan alokasi real-time belum diverifikasi oleh suite ini. Kriteria penerimaan keseluruhan belum terpenuhi.

## Status Verifikasi

- `passed`: `python3 -m unittest -v osc_docs/test_flows/NP02-F.py` — satu uji lulus, tiga dilewati.
- `not run`: kalkulasi PostgreSQL dan alokasi API pada database uji.
- `not run`: integrasi laporan rogue IP ke backend.

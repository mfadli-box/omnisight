# Integrasi Agent Tahap 2

## Objektif

Menjalankan pengiriman telemetri host, probe, metrik Docker, dan event dari Agent Compose.

## Scope/Keputusan

Probe memakai daftar lokal yang dipasang hanya-baca. Monitor Docker demo membaca kontainer dengan label perusahaan Agent. Pengiriman ke backend lokal memakai loopback. Healthcheck menilai pengiriman telemetri host yang diterima backend.

## Hasil Eksekusi

Backend menerima sampel host, probe HTTP dan metrik Docker dari Agent demo. Event penghentian dan restart kontainer demo tercatat setelah restart uji.

## Status Verifikasi

- `passed` — Unit test Go Linux, build Windows amd64, build Docker, serta penerimaan sampel dan event nyata dari Agent Docker.
- `not run` — Eksekusi biner pada host Windows. Relay terminal host dan sinkronisasi Nginx jarak jauh tidak diaktifkan pada demo. Jalur yang digunakan ialah WebSocket Docker lokal dan worker NP01.

# Konektivitas Agent Tahap 1

## Objektif

Memulihkan startup Agent Compose dan mengirim metrik host ke backend.

## Scope/Keputusan

Compose memakai URL loopback eksplisit untuk host yang sama. Endpoint di luar loopback tetap memerlukan HTTPS. Agent mengambil penempatan server dari API dan menyertakan total RAM serta persentase disk pada payload bertanda tangan.

## Hasil Eksekusi

Agent dapat memperoleh konteks perusahaan dan area walaupun penempatan server tidak terkait dengan toko. Config Compose mengisi URL konteks dan ingest secara bawaan.

## Status Verifikasi

`passed` untuk `go test ./...`, build Windows, dan verifikasi ingest HMAC dengan replay pada PostgreSQL sementara.

`passed` pada Compose. PostgreSQL melaporkan heartbeat `ONLINE` dan tiga sampel demo baru dalam jendela 45 detik.

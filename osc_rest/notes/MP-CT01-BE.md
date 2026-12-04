# MP-CT01-BE · Pengelolaan stack Docker

## Objektif

Mengelola stack perusahaan melalui REST API dan membaca metrik Linux melalui Bollard pada socket lokal `/var/run/docker.sock`.

## Scope/Keputusan

- Gunakan `GET /api/v1/ct/stacks/{name}` dengan izin `READ` pada CT01. Respons memuat `services[]` dengan nama layanan, `state`, deskripsi `status` Docker, `cpu_percent`, `memory_bytes`, dan `memory_limit_bytes`. Nilai metrik yang belum tersedia berupa `null`. Persentase CPU dihitung dari dua sampel dan dapat melebihi 100 pada beberapa inti.
- Gunakan `POST /api/v1/ct/stacks/{name}/{action}` dengan izin `EXECUTE`. Aksi `start`, `stop`, dan `restart` berlaku untuk seluruh anggota stack. Aksi `deploy` menerima JSON berikut. Keempat operasi mengembalikan HTTP 204 setelah operasi Docker selesai.

  ```json
  {"compose_yaml":"services:\n  worker:\n    image: example/worker:1\n"}
  ```
- Profil Compose menerima 1–16 layanan, masing-masing dengan `image` lokal dan `container_name` opsional. Image harus dapat berjalan dengan semua kapabilitas Linux dilepas. Nama stack, layanan, dan alias memakai 1–63 huruf kecil ASCII, angka, atau tanda hubung, dengan huruf kecil pada awal nama. Parser menolak atribut Compose tambahan. Docker menerima konfigurasi bertipe melalui socket. Setiap stack mendapat jaringan bridge sendiri.
- Opsional, kirim `env_vars_encrypted` sebagai Base64 standar dari nonce 12 byte, ciphertext, dan tag 16 byte. Enkripsi objek JSON pasangan nama/nilai string dengan AES-256-GCM, kunci khusus `CT01_ENV_KEY` (32 byte dalam Base64 standar), nonce unik per enkripsi, dan AAD UTF-8 `CT01/{company_uuid}/{name}`. UUID memakai format kanonik huruf kecil dengan tanda hubung. Seluruh layanan stack menerima variabel hasil dekripsi sebagai environment Docker.
- Jalankan Compose dengan `-f docker-compose.yml -f osc_rest/compose.ct01.yml`. Isi `CT01_DOCKER_GID` sesuai hasil `stat -c %g /var/run/docker.sock` di host. Pasok `CT01_ENV_KEY` dari pengelola rahasia bila menggunakan environment terenkripsi.

## Hasil Eksekusi

Label perusahaan dan nama stack membatasi pencarian anggota. Operasi lifecycle memakai ID container hasil pencarian. PostgreSQL mengunci operasi mutasi per perusahaan dan stack. Permintaan yang bertabrakan menerima 409. Bila deploy terputus, kirim ulang payload identik untuk melanjutkan layanan tersisa. Deploy dengan YAML atau envelope berbeda pada nama stack yang sudah ada mendapat 409. Anggota yang sudah berjalan tetap aktif ketika deploy layanan berikutnya gagal.

## Status Verifikasi

- `passed` — kompilasi Rust, uji unit parser Compose dan envelope terenkripsi, serta akses HTTP tanpa kredensial pada kelima rute.
- `passed` — uji adapter pada Docker 29.8.0 dengan image sementara. Deploy dua kali menghasilkan satu container. Metrik CPU dan RAM terisi. Status sesudah stop, start, dan restart sesuai harapan. Perusahaan lain dengan nama stack sama menerima hasil tidak ditemukan.
- `passed` — validasi gabungan konfigurasi Docker Compose dengan `config --quiet`.
- `not run` — pengujian HTTP menyeluruh dengan JWT dan PostgreSQL aktif. Berkas QA `osc_docs/test_guard/CT01-G.py` belum tersedia pada checkout ini.

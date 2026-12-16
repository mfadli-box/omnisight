# Frontend OmniSight

Frontend memakai Next.js, Radix UI, dan TanStack Table. Shell mengikuti pola navigasi [Studio Admin](https://studio-admin.arhamkhnz.com/dashboard/default), dengan sidebar desktop, menu geser di ponsel, dan pemilih perusahaan di header.

## Menjalankan di Ubuntu

Jalankan [PostgreSQL](../README.md#menjalankan-basis-data-lokal) dan [REST serta RustFS](../osc_rest/README.md#menjalankan-layanan) terlebih dahulu. Pada volume PostgreSQL baru, bootstrap menerapkan migrasi `site-v1.sql` otomatis. Untuk volume yang sudah ada, bangun ulang image basis data dan terapkan migrasi yang sama dalam transaksi.

```bash
docker compose -f osc_base/compose.yml up -d --build --wait
docker compose -f osc_base/compose.yml exec -T osc_base \
  psql -Xw -U postgres -d omnisight -v ON_ERROR_STOP=1 -1 \
  -f /usr/local/share/omnisight/site-v1.sql
```

Siapkan kunci enkripsi cookie sesi. Direktori secret lokal diabaikan Git dan kunci hanya dibaca frontend melalui secret Compose.

```bash
(
  set -eu
  umask 077
  install -d -m 0700 osc_docs/secrets
  file=osc_docs/secrets/bff_session_secret
  if [ ! -e "$file" ]; then
    (set -C; openssl rand -base64 32 > "$file")
    chmod 0444 "$file"
  fi
)
docker compose -f osc_site/compose.yml up -d --build --wait
```

Teruskan trafik HTTPS dari reverse proxy ke `172.99.6.3:3000` di jaringan `blackbox`. Pertahankan header `Host` dari permintaan browser dan batasi percobaan login di proxy. Endpoint `/api/health` memeriksa kesiapan REST. Browser memanggil API pada origin frontend yang sama melalui BFF Next.js.

### Akses presentasi dari jaringan VM

Gunakan overlay presentasi untuk menerbitkan HTTPS pada port `36663`. Setel `OMNISIGHT_SITE_BIND_IP` ke IP antarmuka VM yang dapat dijangkau peserta. Siapkan `site_tls.crt` dan `site_tls.key` di direktori secret. Sertifikat harus mencantumkan IP tersebut di SAN jika browser mengaksesnya lewat alamat IP. Untuk CA lokal, impor sertifikat CA publik (`site_ca.crt`) ke perangkat presentasi. [Konfigurasi HTTPS Nginx](https://nginx.org/en/docs/http/configuring_https_servers.html)

```bash
docker compose --env-file osc_docs/secrets/omnisight.env \
  -f osc_site/compose.yml -f osc_site/compose.presentation.yml up -d --build --wait
```

Proxy berada di `172.99.6.5`. Port PostgreSQL, REST, RustFS, dan agen tetap di jaringan internal Docker. Proxy membatasi percobaan login dan meneruskan koneksi WebSocket bila diperlukan. [Publikasi port Docker](https://docs.docker.com/engine/network/port-publishing/) · [Proxy WebSocket Nginx](https://nginx.org/en/docs/http/websocket.html)

## Masuk dan berganti perusahaan

- Buka `/login`, masukkan kode perusahaan, nama pengguna, dan kata sandi. Kode perusahaan dicari lewat REST. `OMNISIGHT_COMPANIES` opsional menyediakan daftar pintasan perusahaan pada form awal.
- Untuk akun pegawai yang memakai HRIS, REST menentukan jalur autentikasi. Pemulihan memakai hash Argon2id yang sudah tersimpan untuk perusahaan tersebut, menampilkan peringatan, dan tetap meminta MFA jika aktif.
- Pemilih perusahaan menampilkan keanggotaan dari REST. Saat berganti perusahaan, pengguna masuk lagi di perusahaan tujuan. Menu dan API mengikuti izin di perusahaan dalam sesi.
- Buka `/platform/login` untuk akun `root` dengan TOTP setelah [aktivasi platform](../osc_rest/README.md#mengaktifkan-administrator-platform). Halaman perusahaan dapat memprovisikan perusahaan dan administrator tenant pertama. Sesi platform dan tenant memakai cookie terenkripsi yang berbeda.

## Verifikasi

Jalankan `npm ci`, `npm run typecheck`, `npm run lint`, dan `npm audit --omit=dev` dari direktori `osc_site`. Uji Python [test_rest_stack.py](../osc_docs/test_flows/test_rest_stack.py) mencakup kontrak REST untuk pencarian perusahaan, sesi, dan konteks workspace.

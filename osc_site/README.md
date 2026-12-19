# Frontend OmniSight

Frontend memakai Next.js, Radix UI, dan TanStack Table. Layout dasbor Default dan halaman login dua kolom diadaptasi dari Studio Admin. Tema Default memakai Geist, palet netral, sidebar desktop, dan drawer ponsel. Pencarian halaman di header dapat dibuka dengan `Ctrl+J` atau `⌘J` dan menampilkan menu sesuai hak tenant aktif. [Demo Studio Admin](https://studio-admin.arhamkhnz.com/dashboard/default)

Kode sumber acuan dipatok ke commit `8ea61cb3`. Katalog lokal menyimpan komponen asli, contoh halaman, gambar pratinjau, dan token tema untuk dipakai saat memilih tampilan baru. [Katalog Studio Admin](../osc_docs/references/studio-admin-radix/README.md) · [LICENSE.studio-admin](LICENSE.studio-admin)

## Menjalankan di Ubuntu

Jalankan [PostgreSQL](../README.md#menjalankan-basis-data-lokal) dan [REST serta RustFS](../osc_rest/README.md#menjalankan-layanan) terlebih dahulu. Pada volume PostgreSQL baru, bootstrap menerapkan `site-v1.sql` dan `navigation-v1.sql`. Untuk volume lama, bangun ulang image basis data dan terapkan kedua berkas dalam satu transaksi sebelum memperbarui REST dan frontend. Uptime memakai izin `MS02` dan menu Telemetri memakai `MS01`.

```bash
docker compose -f osc_base/compose.yml up -d --build --wait
docker compose -f osc_base/compose.yml exec -T osc_base \
  psql -Xw -U postgres -d omnisight -v ON_ERROR_STOP=1 -1 \
  -f /usr/local/share/omnisight/site-v1.sql \
  -f /usr/local/share/omnisight/navigation-v1.sql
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

- Buka `/login`, pilih perusahaan dengan mencari kode atau nama, lalu isi nama pengguna dan kata sandi. Pencarian dari REST menampilkan kode dan nama perusahaan aktif, hingga 12 hasil per kueri. `OMNISIGHT_COMPANIES` opsional menyediakan pintasan pada form awal.
- Pilihan data seperti perusahaan, area, role, toko, aset, teknisi, konektor, dan agen memakai `SearchableCombobox` di formulir terkait. Nilai yang tersimpan mengikuti pengenal record yang dipilih.
- Untuk akun pegawai yang memakai HRIS, REST menentukan jalur autentikasi. Pemulihan memakai hash Argon2id yang sudah tersimpan untuk perusahaan tersebut, menampilkan peringatan, dan tetap meminta MFA jika aktif.
- Pemilih perusahaan menampilkan keanggotaan dari REST. Saat berganti perusahaan, pengguna masuk lagi di perusahaan tujuan. Menu dan API mengikuti izin di perusahaan dalam sesi.
- Buka `/platform/login` untuk akun `root` dengan TOTP setelah aktivasi platform. Pada halaman **Perusahaan**, pilih **Edit** di kolom **Tindakan** untuk mengubah kode, nama, URL HRIS, atau status, lalu pilih **Simpan perusahaan**. Gunakan **Tambah perusahaan** untuk membuat perusahaan dan akun Company Admin awal. Sesi platform dan tenant memakai cookie terenkripsi yang berbeda. [Aktivasi platform](../osc_rest/README.md#mengaktifkan-administrator-platform)
- Pada baris perusahaan, pilih **Buat Super Admin**, isi nama pengguna baru, nama lengkap, dan kata sandi lokal, lalu pilih **Buat akun**. Setelah berhasil, pilih **Buka login perusahaan**, pilih perusahaan yang sama, dan masuk dengan akun baru. Akun Super Admin Perusahaan mendapat akses sesuai penugasan perusahaan dan area.

## Verifikasi

Jalankan `npm ci`, `npm run typecheck`, `npm run lint`, dan `npm audit --omit=dev` dari direktori `osc_site`. Uji Python [test_rest_stack.py](../osc_docs/test_flows/test_rest_stack.py) mencakup kontrak REST untuk pencarian perusahaan, sesi, dan konteks workspace.

## Dasar tabel

Gunakan [DataTable](src/components/ui/data-table/DataTable.tsx) untuk daftar data. Komponen ini menyediakan pencarian, pengurutan, panel filter, pilihan kolom, paginasi, serta ekspor CSV, JSON, dan XLSX. Gunakan `actions` untuk tindakan yang berlaku pada seluruh tabel, dan `columnDef.meta.filterOptions` untuk filter dengan pilihan tetap seperti status. [Daftar perusahaan platform](src/features/platform/PlatformCompanies.tsx)

Untuk daftar yang dipaginasi REST, teruskan `ServerTableState` melalui prop `server`. Gunakan `canExport` sesuai izin yang dikembalikan REST. Ekspor tabel lokal memuat hasil filter dari seluruh halaman, sedangkan ekspor tabel yang dipaginasi REST memuat baris pada halaman aktif.

Tampilan yang membutuhkan struktur sel khusus, seperti matriks izin, memakai [TableFrame](src/components/ui/data-table/TableFrame.tsx) untuk kerangka tabel dan gulir horizontal.

Setiap judul kolom dan baris data tetap satu baris. Bila lebar tabel melebihi ruang yang tersedia, gulir horizontal berada di dalam bingkai tabel. Teks hingga 100 karakter ditampilkan utuh. Teks yang lebih panjang menampilkan 100 karakter pertama dan tanda elipsis. Arahkan penunjuk, fokuskan dengan papan ketik atau ketuk teks untuk membaca isi lengkap di tooltip.

DataTable menerapkan [CellText](src/components/ui/data-table/CellText.tsx) secara otomatis pada kolom standar. Untuk kolom dengan fungsi `cell` sendiri, bungkus teks dinamis dengan `<CellText>{teks}</CellText>`. Gabungkan nilai majemuk dalam satu teks dan gunakan prop `formatted` bila nilai pendek membutuhkan tampilan khusus. Pertahankan nilai asli pada accessor agar pencarian, pengurutan, filter dan ekspor menggunakan data lengkap.

### Registrasi agen Windows dan penerimaan metrik

Di Telemetri Sistem, pengguna dengan izin lihat inventaris server dan tambah MS01 dapat memilih server perusahaan dan mendaftarkan agen. Rotasi membutuhkan izin ubah MS01 serta server yang sudah terikat. API proxy mengirim unduhan `hmac_key` tanpa cache. Simpan kunci di luar paket. Rotasi langsung menggantikan kunci lama. Lihat [uji Windows](../osc_docs/test_flows/windows/README.md).

Nginx presentasi membutuhkan CA publik listener di `OMNISIGHT_TELEMETRY_CA_FILE` (default `osc_docs/secrets/telemetry_ca.crt`). Pastikan UID 101 dapat membaca berkas CA. Sertifikat listener harus mencakup IP 172.99.6.2. Buat ulang osc_main saat menambah mount. Periksa nginx -t dan pastikan POST tanpa tanda tangan ke `/api/v1/telemetry/ingest` menghasilkan 401. Jalur ini khusus untuk agen dengan header X-Signature. URL manajemen tetap memakai sesi tenant melalui BFF.

### Telemetri Sistem · Manajemen Agen

Klik Manajemen Agen untuk membuka inventaris perusahaan aktif. Pilih ID agen untuk melihat konfigurasi yang dilaporkan, rencana administrator dan 100 peristiwa terbaru. Gunakan Atur Endpoint untuk mencatat origin HTTPS tanpa path. Terapkan rencana di mesin agen menggunakan [panduan A3.3](../osc_auto/packaging/windows/README.md). Periksa kembali hasil laporan setelah sinkronisasi. Tombol Lihat Metrik mengembalikan tampilan grafik.

Status layanan diturunkan dari mode eksekusi pada laporan langsung dan kesegaran koneksi. Saat offline, status layanan tidak diketahui. Agen lama tetap dapat menampilkan status koneksi, jalur, selisih jam dan antrean sesuai dukungan versi.

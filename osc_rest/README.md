# REST API dan RustFS

REST API dibangun dengan Rust 1.100.1 dan Axum 0.8.9. Aplikasi memakai koneksi SCRAM PostgreSQL dengan role `omnisight_user` serta API S3 RustFS 1.0.7. Dockerfile RustFS memakai image resmi yang dikunci dengan digest dan memperbarui paket sistem Alpine saat build. [Rilis Rust](https://blog.rust-lang.org/releases/) · [Rilis RustFS](https://github.com/rustfs/rustfs/releases/tag/1.0.7)

## Menjalankan layanan

Jalankan dari root repositori pada host Ubuntu. Siapkan [PostgreSQL](../README.md#menjalankan-basis-data-lokal) di `172.99.6.1`. Compose menggunakan jaringan Docker eksternal `blackbox` dan tidak menerbitkan port ke host. Endpoint aplikasi ada di `http://172.99.6.2:8080` dan endpoint S3 ada di `http://172.99.6.6:9000`. Konsol RustFS dinonaktifkan. Gunakan proxy dengan TLS dan pembatasan percobaan login sebelum menerima trafik pengguna. Untuk deployment produksi, atur TLS atau jaringan khusus untuk jalur penyimpanan. [Dokumentasi Docker RustFS](https://docs.rustfs.com/en/installation/container/docker)

Jalankan blok ini untuk membuat secret lokal yang masih kosong. `db_password` berasal dari tahap PostgreSQL. Direktori `osc_docs/secrets/` diabaikan Git. Izin direktori 0700 melindungi berkas host dan izin berkas 0444 membuat secret dapat dibaca UID non-root di container.

```bash
(
  set -eu
  umask 077
  install -d -m 0700 osc_docs/secrets
  for name in jwt_secret mfa_key; do
    file="osc_docs/secrets/$name"
    if [ ! -e "$file" ]; then
      (set -C; openssl rand -base64 32 > "$file")
      chmod 0444 "$file"
    fi
  done
  for name in rustfs_admin_access_key rustfs_app_access_key rustfs_admin_secret_key rustfs_app_secret_key; do
    file="osc_docs/secrets/$name"
    if [ ! -e "$file" ]; then
      (set -C; openssl rand -hex 24 > "$file")
      chmod 0444 "$file"
    fi
  done
)
docker compose -f osc_rest/compose.yml up -d --build --wait osc_safe
sh osc_rest/init-rustfs.sh
docker compose -f osc_rest/compose.yml up -d --build --wait
curl --noproxy '*' --fail http://172.99.6.2:8080/healthz
```

Skrip inisialisasi membuat bucket `dms` dan `reports`, lalu menyiapkan akun IAM REST dengan izin baca, tulis, dan hapus objek di kedua bucket tersebut. Secret admin hanya dipasang di RustFS. Untuk memutar secret aplikasi, jalankan kembali skrip dengan secret aplikasi baru, buat ulang container REST, lalu cabut akun lama melalui CLI RustFS. [RustFS IAM](https://docs.rustfs.com/en/security-compliance/iam)

## Autentikasi dan tenant

- `GET /api/v1/auth/companies/{code}` mencari UUID perusahaan aktif berdasarkan kode sebelum login. Respons berisi ID perusahaan yang cocok.
- `POST /api/v1/auth/login` menerima `username`, `password`, dan `company_id`. Saat mengirim ID melalui body dan `X-Company-ID`, gunakan nilai yang sama.
- `POST /api/v1/auth/mfa/verify` menerima `challenge_token` dan `code`. `POST /api/v1/auth/refresh` menerima `refresh_token`. Kedua route memakai `X-Company-ID`. Logout memerlukan token akses dan header tenant.
- Tanpa HRIS, login memverifikasi hash lokal Argon2id. Pada perusahaan dengan HRIS, akun pegawai memakai HRIS, sedangkan akun nonpegawai memakai hash lokal. Setelah login HRIS lengkap berhasil, API menyimpan hash recovery untuk pasangan pengguna dan perusahaan itu.
- Tetapkan `OMNISIGHT_HRIS_ALLOWED_HOSTS` dengan daftar hostname yang dipisahkan koma. Endpoint ASMX memakai formulir POST HTTPS. Penolakan eksplisit menolak login. Jika HRIS tidak tersedia atau respons di luar kontrak, API memeriksa kata sandi yang dikirim terhadap hash recovery dan mengembalikan `fallback_notice: true` pada challenge atau sesi yang berhasil.
- REST mengikat token ke perusahaan dan sesi aktif. Akses menu mengikuti matriks izin, sedangkan akses area mengikuti cakupan modul dan penugasan pengguna.
- `GET /api/v1/protected/workspace` mengembalikan keanggotaan perusahaan aktif dan kode submodul yang dapat dilihat di perusahaan dalam sesi. Frontend memakai respons ini untuk pemilih perusahaan dan navigasi.

## Mengaktifkan administrator platform

Volume PostgreSQL baru memasang [fungsi platform](../osc_base/migrations/platform-v1.sql) saat bootstrap. Pada volume yang dibuat sebelum tahap REST, buat ulang container basis data memakai image terbaru dan jalankan perintah migrasi berikut. Volume data tetap dipakai.

```bash
docker compose -f osc_base/compose.yml up -d --build --wait
docker compose -f osc_base/compose.yml exec -T osc_base \
  psql -Xw -U postgres -d omnisight -v ON_ERROR_STOP=1 -1 \
  -f /usr/local/share/omnisight/platform-v1.sql
```

Siapkan `db_platform_password`, `root_password`, dan `root_totp` dalam direktori secret. Buat kata sandi role database sebagai nilai unik yang berbeda dari kata sandi `root` aplikasi. Kata sandi aplikasi berukuran 12 hingga 1.024 byte dan `root_totp` memuat 20 byte acak dalam Base64. Daftarkan byte TOTP yang sama pada autentikator dalam format Base32, dengan SHA-1, enam digit, dan periode 30 detik. Simpan seed dan kata sandi di pengelola rahasia.

Di sesi admin PostgreSQL lokal, jalankan `\password omnisight_platform`, masukkan isi `db_platform_password`, lalu jalankan `ALTER ROLE omnisight_platform LOGIN`. Pada shell Bash, teruskan hasil `root-setup-sql` langsung ke PostgreSQL agar hash dan seed terenkripsi tidak dicetak ke terminal. Jalankan dari root proyek ketika container REST belum berjalan.

```bash
set -o pipefail
root_id=$(docker compose -f osc_base/compose.yml exec -T osc_base \
  psql -XwAt -U postgres -d omnisight -c 'SELECT id FROM public.dat_user WHERE is_platform_root')
docker compose -f osc_rest/compose.yml run --rm --no-deps -T \
  -v "$PWD/osc_docs/secrets/root_password:/run/secrets/root_password:ro" \
  -v "$PWD/osc_docs/secrets/root_totp:/run/secrets/root_totp:ro" \
  osc_rest root-setup-sql "$root_id" /run/secrets/root_password /run/secrets/root_totp \
  | docker compose -f osc_base/compose.yml exec -T osc_base \
      psql -Xwq -U postgres -d omnisight -v ON_ERROR_STOP=1
docker compose -f osc_rest/compose.yml -f osc_rest/compose.platform.yml up -d --wait
```

`POST /api/v1/platform/login` menerima `password` dan `mfa_code`. JWT platform berlaku 10 menit. `GET /api/v1/platform/companies` menampilkan daftar perusahaan. `POST /api/v1/platform/companies` membuat perusahaan dan admin tenant awal dalam satu transaksi. Kirim `code`, `name`, `admin_username`, `admin_name`, `admin_password`, serta `hris_url` bila ada. `POST /api/v1/platform/logout` mencabut sesi. Route platform memakai bearer token platform, dan route tenant memakai token tenant. Aktivitas login, pembuatan perusahaan, dan logout dicatat di audit platform.

Untuk perusahaan yang diminta, gunakan kode `CKU` dan nama `PT Circleka Indonesia Utama` saat provisioning.

## Verifikasi dan cakupan

Jalankan `cargo test --locked` dan `cargo clippy --locked --all-targets -- -D warnings` dari `osc_rest/`. Uji Python di [test_rest_stack.py](../osc_docs/test_flows/test_rest_stack.py) memakai dua proyek Compose uji dan root yang diprovisikan pada volume baru. Tentukan nama proyek basis data yang berakhiran `-check` lewat `OMNISIGHT_DB_TEST_PROJECT` dan direktori secret fixture melalui `OMNISIGHT_REST_TEST_SECRETS`. Uji membuat data fixture pada proyek itu.

Modul yang dipulihkan mencakup Settings, RBAC, audit, MCP, pengelolaan Nginx, CMDB dan IPAM, monitoring, alert, SIEM, PAM, DMS, finansial, tiket, dan pelaporan. Aktivasi konektor eksternal memerlukan konfigurasi masing-masing. Prosedur PostgreSQL menyediakan agregasi dan pemeliharaan berkala. Eksekusi terjadwal mengikuti tahap `osc_auto`. Catatan `notes/20261207-*` dan `notes/20261208-*` mendokumentasikan implementasi terdahulu.

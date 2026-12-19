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

- `GET /api/v1/auth/companies?q=...` mendukung pencarian kode atau nama sebelum login. Respons berisi kode dan nama maksimal 12 perusahaan aktif. Pencarian kosong mengembalikan daftar kosong, dan satu karakter hanya mencocokkan kode persis.
- `GET /api/v1/auth/companies/{code}` mencari UUID perusahaan aktif berdasarkan kode sebelum login. BFF memakai route ini setelah pengguna memilih hasil pencarian.
- `POST /api/v1/auth/login` menerima `username`, `password`, dan `company_id`. Saat mengirim ID melalui body dan `X-Company-ID`, gunakan nilai yang sama.
- `POST /api/v1/auth/mfa/verify` menerima `challenge_token` dan `code`. `POST /api/v1/auth/refresh` menerima `refresh_token`. Kedua route memakai `X-Company-ID`. Logout memerlukan token akses dan header tenant.
- Tanpa HRIS, login memverifikasi hash lokal Argon2id. Pada perusahaan dengan HRIS, akun pegawai memakai HRIS, sedangkan akun nonpegawai memakai hash lokal. Setelah login HRIS lengkap berhasil, API menyimpan hash recovery untuk pasangan pengguna dan perusahaan itu.
- Gunakan `NAX_HRIS_ALLOWED_HOSTS` atau variabel lama `OMNISIGHT_HRIS_ALLOWED_HOSTS`. Pisahkan entri dengan koma. Hostname polos memberi izin HTTPS port 443. URL HTTP lokal lengkap memberi izin POST pada alamat persis. Awalan `GET ` pada URL HTTP ASMX lokal memilih GET khusus endpoint itu. Penolakan eksplisit menolak login. Jika HRIS tidak tersedia atau respons di luar kontrak, API memeriksa kata sandi yang dikirim terhadap hash recovery dan mengembalikan `fallback_notice: true` pada challenge atau sesi yang berhasil.
- REST mengikat token ke perusahaan dan sesi aktif. Akses menu mengikuti matriks izin, sedangkan akses area mengikuti cakupan modul dan penugasan pengguna.
- `GET /api/v1/protected/workspace` mengembalikan keanggotaan perusahaan aktif dan kode submodul yang dapat dilihat di perusahaan dalam sesi. Frontend memakai respons ini untuk pemilih perusahaan dan navigasi.

## Identitas agen telemetri

`GET /api/v1/telemetry/metrics` memerlukan izin lihat `MS01`. Daftar agen dibatasi ke perusahaan sesi dan memuat `server_id`, `credential_active`, status, dan `last_seen_at`. Parameter `agent_id` memilih riwayat sampel dari agen di perusahaan yang sama. Pengelolaan monitor dan Uptime memakai izin `MS02`.

Aktifkan `compose.telemetry.yml` dengan TLS listener dan rahasia master terpisah di `osc_docs/secrets/telemetry_master_key`. Buat nilainya dengan `openssl rand -base64 32` dan lindungi direktori seperti pada penyiapan secret REST. Gunakan master yang sama pada replika REST dan simpan salinan pemulihannya. Setiap agen hanya menerima nilai `hmac_key` miliknya. PostgreSQL menyimpan versi kredensial, sementara REST menurunkan kunci dari master, perusahaan, ID agen, dan versi tersebut.

Gunakan token tenant, `X-Company-ID`, dan jalur HTTPS yang dipercaya untuk ketiga operasi berikut. Pilih `server_id` dari inventaris perusahaan tersebut.

| Operasi | Route | Izin `MS01` | Input dan hasil |
| --- | --- | --- | --- |
| Registrasi | `POST /api/v1/telemetry/agents` | Tambah | Body `agent_id` dan `server_id`. Respons `201` memuat `hmac_key`. ID agen unik dengan 1–128 karakter huruf ASCII, angka, `_`, atau `-`. |
| Rotasi atau penerbitan untuk agen lama | `POST /api/v1/telemetry/agents/{agent_id}/rotate` | Ubah | Body `server_id`. Untuk agen yang sudah terikat, gunakan server yang sama. Respons `200` memuat kunci baru dan kunci sebelumnya langsung ditolak. |
| Cabut | `DELETE /api/v1/telemetry/agents/{agent_id}` | Hapus | Respons `204`. Kredensial dicabut, status menjadi offline, dan riwayat tetap tersedia. |

Simpan `hmac_key` langsung sebagai secret agen. Nilainya dikembalikan saat penerbitan atau rotasi. Audit menyimpan identitas operasi tanpa kunci.

Volume baru memasang [migrasi identitas agen](../osc_base/migrations/agent-identity-v1.sql) saat bootstrap. Pada volume lama, terapkan migrasi satu kali dari root repositori sebelum memperbarui REST.

```bash
docker compose -f osc_base/compose.yml exec -T osc_base \
  psql -Xw -U postgres -d omnisight -v ON_ERROR_STOP=1 --single-transaction \
  < osc_base/migrations/agent-identity-v1.sql
```

Siapkan server dan rahasia master sebelum pergantian listener. Terbitkan kredensial lewat rotasi untuk setiap agen lama, pasang kunci yang diterima, lalu restart agen. Kunci HMAC lama akan berhenti berlaku pada listener baru. [Konfigurasi agen](../osc_auto/README.md#telemetri-docker)

## Mengaktifkan administrator platform

Volume PostgreSQL baru memasang [fungsi platform](../osc_base/migrations/platform-v1.sql) saat bootstrap. Untuk volume lama, migrasi `role-sa-v1.sql` mempertahankan role global `SUPER_ADMIN` dan `COMPANY_ADMIN` beserta penugasannya, mengganti kodenya menjadi `SA` dan `CA`, serta menghapus role lain. Cadangkan katalog role, matriks izin, dan penugasan sebelum menerapkan migrasi. Jalankan migrasi dan fungsi platform dalam satu transaksi sebelum menjalankan versi REST terbaru.

```bash
docker compose -f osc_base/compose.yml up -d --build --wait
docker compose -f osc_base/compose.yml exec -T osc_base \
  psql -Xw -U postgres -d omnisight -v ON_ERROR_STOP=1 -1 \
  -f /usr/local/share/omnisight/role-sa-v1.sql \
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

`POST /api/v1/platform/login` menerima `password` dan `mfa_code`. JWT platform berlaku 10 menit. `GET /api/v1/platform/companies` menampilkan daftar perusahaan beserta URL HRIS. `POST /api/v1/platform/companies` membuat perusahaan dan akun Company Admin (`CA`) awal dalam satu transaksi. Kirim `code`, `name`, `admin_username`, `admin_name`, `admin_password`, serta `hris_url` bila ada.

`PATCH /api/v1/platform/companies/{company_id}` menerima perubahan `code`, `name`, `hris_url`, dan `is_active`. Kirim `hris_url: null` untuk melepas integrasi. API menyimpan atribut yang dikirim dan mengembalikan `204` setelah perubahan dan audit tersimpan. Kode duplikat menghasilkan `409`, sedangkan UUID perusahaan yang tidak ditemukan menghasilkan `404`.

`POST /api/v1/platform/companies/{company_id}/super-admins` membuat akun lokal dengan `admin_username`, `admin_name`, dan `admin_password`. Gunakan nama pengguna baru. Respons `201` mengembalikan `user_id`. Nama pengguna yang sudah dipakai menghasilkan `409`, sedangkan UUID perusahaan yang tidak ditemukan menghasilkan `404`. Akun memakai role `SA` dengan cakupan perusahaan dan area yang ditugaskan. Hak lintas perusahaan memerlukan penugasan `SA` dengan `platform_scope`. Akun masuk melalui `/api/v1/auth/login` dengan UUID perusahaan penugasan.

`POST /api/v1/platform/logout` mencabut sesi. Route platform memakai bearer token platform, dan route tenant memakai token tenant. Audit platform mencatat login, pembuatan dan perubahan perusahaan, pembuatan Super Admin Perusahaan, serta logout.

Untuk perusahaan yang diminta, gunakan kode `CKU` dan nama `PT Circleka Indonesia Utama` saat provisioning.

## Verifikasi dan cakupan

Jalankan `cargo test --locked` dan `cargo clippy --locked --all-targets -- -D warnings` dari `osc_rest/`. Uji Python di [test_rest_stack.py](../osc_docs/test_flows/test_rest_stack.py) memakai dua proyek Compose uji dan root yang diprovisikan pada volume baru. Tentukan nama proyek basis data yang berakhiran `-check` lewat `OMNISIGHT_DB_TEST_PROJECT` dan direktori secret fixture melalui `OMNISIGHT_REST_TEST_SECRETS`. Uji membuat data fixture pada proyek itu.

Modul yang dipulihkan mencakup Settings, RBAC, audit, MCP, pengelolaan Nginx, CMDB dan IPAM, monitoring, alert, SIEM, PAM, DMS, finansial, tiket, dan pelaporan. Aktivasi konektor eksternal memerlukan konfigurasi masing-masing. Prosedur PostgreSQL menyediakan agregasi dan pemeliharaan berkala. Eksekusi terjadwal mengikuti tahap `osc_auto`. Catatan `notes/20261207-*` dan `notes/20261208-*` mendokumentasikan implementasi terdahulu.

## A2.1 — audit perpindahan endpoint

Administrator berizin ubah MS01 dapat mencatat rencana untuk agen aktif di perusahaan sesi melalui `POST /api/v1/telemetry/agents/{agent_id}/endpoint-plan` dengan Bearer token dan `X-Company-ID`. Gunakan origin HTTPS tanpa path, query, fragmen atau kredensial. Nilai secondary boleh tidak disertakan.

```json
{"primary":"https://utama.example.org:8443","secondary":"https://cadangan.example.org:8443"}
```

Respons 204 menandakan pencatatan AGENT_ENDPOINT_PLANNED beserta user_id dan perusahaan di log_audit_trail. Rencana tidak mengubah tujuan agen dari jarak jauh. Terapkan konfigurasi pada host. Riwayat AGENT_ENDPOINT_CHANGED mencatat laporan pertama dan perubahan origin atau peran dari sampel langsung bertanda tangan. Nilai ini berasal dari agen, sehingga tidak membuktikan identitas operator yang mengubah konfigurasi lokal. Bandingkan dengan rencana administrator berdasarkan company_id, resource_id dan waktu. API metrics mengembalikan active_endpoint dan endpoint_role pada inventaris MS01. Klien lama dapat menghasilkan nilai null.

Retry memakai nonce baru dengan sample_id tetap. Kunci baris agen menyerialkan penyimpanan dan pemeriksaan duplikat berdasarkan perusahaan, agen dan sample_id pada seluruh riwayat yang masih tersimpan. Terapkan [indeks pencarian](../osc_base/migrations/telemetry-buffer-v2.sql) di luar transaksi untuk database lama. Sampel buffered menyimpan collected_at asli pada payload. Untuk trx_agent_telemetry.received_at, REST mengoreksi waktu pengambilan bila selisih detik antara timestamp pengiriman terautentikasi dan waktu penerimaan melampaui dua detik. Waktu historis tidak melewati waktu penerimaan. Usia maksimal adalah 24 jam dengan toleransi dua menit. Sinkronkan jam agen dan server agar waktu pengambilan mendekati waktu sebenarnya. Batas waktu autentikasi permintaan tetap sama. Sampel historis tidak mengganti trx_telemetry_latest atau menimbulkan perubahan endpoint. Respons metrics memuat queue_depth dari sampel langsung terakhir atau null untuk agen lama dan last_sync_at dari waktu penerimaan sampel langsung tersebut.

## Webhook HTTPS MS03

`compose.alerts.yml` adalah overlay opsional untuk REST. Selama tujuan belum tersedia, biarkan overlay di luar stack aktif dan jangan buat kanal. Daftar izin bawaan kosong. Kunci enkripsi lokal berisi 32 byte acak dalam format Base64 dan dipasang hanya saat overlay digunakan. Pertahankan kunci yang sama untuk membaca konfigurasi kanal yang telah dienkripsi.

Setelah ada tujuan yang disetujui, siapkan `OMNISIGHT_ALERT_APPROVED_WEBHOOKS` dalam berkas lingkungan privat sebagai larik pasangan UUID perusahaan dan URL tujuan. Struktur berikut memakai data contoh.

```json
[["11111111-1111-4111-8111-111111111111","https://hooks.example.org/alerts"]]
```

Gunakan nama domain HTTPS port 443 tanpa kredensial, parameter kueri, fragmen atau token di URL. Tujuan harus lolos pemeriksaan alamat publik oleh konektor. Sertakan overlay di samping berkas Compose REST, platform dan telemetri. Validasi dengan `docker compose config -q` sebelum menerapkan perubahan. Penambahan kanal melalui halaman Peringatan dan Insiden langsung mengaktifkannya. Pastikan penerima menyetujui pengujian sebelum mengirim notifikasi.

## HRIS jaringan lokal

Contoh sintetis untuk beberapa perusahaan dalam satu instalasi Compose.

```dotenv
NAX_HRIS_ALLOWED_HOSTS="hris.example.org,GET http://hris-a.local/Login.asmx/CheckLogin,GET http://hris-b.local/Login.asmx/CheckLogin,http://hris-c.local:8080/Login.asmx/CheckLogin"
```

Simpan konfigurasi di berkas lingkungan privat instalasi. Terapkan ulang layanan REST setelah perubahan. Pada formulir perusahaan masukkan hanya URL tanpa awalan metode, parameter, nama pengguna atau kata sandi. Pertahankan kapitalisasi jalur. Dua contoh pertama setelah hostname HTTPS memakai GET dan endpoint terakhir memakai POST. Setiap URL HTTP memerlukan persetujuan terpisah, termasuk jika port atau jalurnya berbeda. Jangan menambahkan URL yang sama dengan metode berbeda.

Resolver menolak hasil campuran dan tujuan HTTP di luar 10.0.0.0/8, 172.16.0.0/12 atau 192.168.0.0/16. Klien menolak redirect dan tidak memakai proxy lingkungan. Login ASMX menggunakan parameter uLogin dan uPaswd yang dikodekan saat permintaan dikirim. Alamat berparameter tidak boleh disimpan di konfigurasi, basis data, dokumentasi atau log. HTTP tidak mengenkripsi trafik. Pada server HRIS dan perantara nonaktifkan pencatatan parameter GET, batasi jaringan dan rencanakan HTTPS.

Uji simulator lokal tersedia melalui `cargo test --test hris_local -- --ignored` dengan `NAX_TEST_HRIS_BIND` diisi alamat IPv4 privat milik mesin penguji.

### MS01 · Manajemen Agen A3.3

`GET /api/v1/telemetry/options` menyediakan izin tambah, ubah dan ekspor untuk pengguna yang dapat melihat MS01. `GET /api/v1/telemetry/agents/{agent_id}/history` mengembalikan rencana endpoint terakhir serta 100 peristiwa terbaru untuk agen di perusahaan aktif. Respons dibatasi pada waktu, jenis tindakan, versi dan origin terkait. ID di luar perusahaan menghasilkan 404. Rencana menggunakan POST endpoint-plan yang sudah tersedia dan harus diterapkan oleh admin di mesin tujuan.

Pada laporan langsung, agen A3.3 menyertakan `agent_info` berisi versi, mode eksekusi, origin utama dan cadangan serta penanda pemasangan Windows jika tersedia. REST mencatat perubahan versi atau penanda bersama transaksi sampel langsung. Waktu peristiwa menunjukkan waktu laporan diterima. `clock_offset_seconds` dihitung dari timestamp pengiriman yang terautentikasi dikurangi waktu REST. Nilai positif berarti agen lebih maju. Latensi memengaruhi perkiraan ini. Sampel tertunda tidak membawa informasi instalasi.

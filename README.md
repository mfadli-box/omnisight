# OmniSight

OmniSight adalah platform pengelolaan infrastruktur dan operasi DevSecOps yang dikembangkan secara bertahap. Stack memakai PostgreSQL 19.0, REST API Rust/Axum, penyimpanan RustFS, frontend Next.js dengan Radix UI, serta agen dan penjadwal Go untuk Linux dan Windows.

Lihat [pedoman pembangunan](osc_docs/planning/RE-001.md) untuk kebutuhan, alokasi IP, keputusan template, dan pemetaan 15 sistem referensi. Lihat [AGENTS.md](AGENTS.md) untuk pembagian tanggung jawab dan aturan kerja.

## Struktur

| Lokasi | Isi |
| --- | --- |
| [`osc_base/`](osc_base/) | Image PostgreSQL, Compose, [skema awal](osc_base/migrations/final-v1.sql), HBA, dan [catatan basis data](osc_base/notes/20261216-001.md) |
| [`osc_rest/`](osc_rest/) | REST API, autentikasi dan RBAC, integrasi RustFS, serta Compose |
| [`osc_site/`](osc_site/README.md) | Frontend responsif, sesi tenant, dan administrasi platform |
| [`osc_auto/`](osc_auto/README.md) | Agen dan penjadwal Go |
| [`osc_note/`](osc_note/) | Catatan keputusan dan pengerjaan proyek |
| [`osc_docs/planning/`](osc_docs/planning/) | Permintaan, rencana, dan kriteria penerimaan |
| [`osc_docs/references/`](osc_docs/references/studio-admin-radix/README.md) | Katalog komponen dan acuan tampilan Studio Admin |
| [`osc_docs/test_flows/`](osc_docs/test_flows/) dan [`test_guard/`](osc_docs/test_guard/) | Uji fungsional dan keamanan berbasis Python |
| `osc_docs/secrets/` | Berkas rahasia lokal yang diabaikan Git |

## Menjalankan basis data lokal

Jalankan dari root proyek pada host Ubuntu dengan Docker Engine dan Docker Compose. Compose memakai jaringan Docker eksternal `blackbox` dengan subnet `172.99.0.0/16`. PostgreSQL menempati `172.99.6.1`. Pastikan jaringan tersedia dan alamat tersebut bebas sebelum menjalankan proyek. Jika jaringan sudah ada, gunakan jaringan itu. Perintah pembuatan berikut berlaku untuk host baru dengan subnet yang tersedia.

```bash
docker network inspect blackbox
# Jika jaringan belum tersedia dan subnet bebas:
# docker network create --subnet 172.99.0.0/16 --gateway 172.99.254.254 blackbox
```

Siapkan dua berkas dengan isi berbeda di `osc_docs/secrets/`, yaitu `db_admin_password` dan `db_password`. Direktori lokal memakai izin `0700`. Berkas yang di-mount harus dapat dibaca pengguna `postgres` di container. Contoh pembuatan berikut memakai OpenSSL dan mempertahankan berkas yang sudah ada.

```bash
(
  set -eu
  umask 077
  mkdir -p osc_docs/secrets
  chmod 0700 osc_docs/secrets
  for name in db_admin_password db_password; do
    file="osc_docs/secrets/$name"
    if [ ! -e "$file" ]; then
      (set -C; openssl rand -hex 32 > "$file")
      chmod 0444 "$file"
    fi
  done
)
```

```bash
docker compose -f osc_base/compose.yml up -d --build --wait
docker compose -f osc_base/compose.yml ps
docker compose -f osc_base/compose.yml exec osc_base psql -Xw -U postgres -d omnisight
```

Bootstrap menerapkan skema pada volume kosong dan menetapkan kata sandi role runtime dari secret dalam satu transaksi. Data awal berisi katalog sistem dan akun aplikasi `root` yang nonaktif. Administrator PostgreSQL memakai soket lokal dari container. Role aplikasi memakai SCRAM dari alamat REST `172.99.6.2` atau loopback container. Port PostgreSQL tidak dipublikasikan ke host. [Compose](osc_base/compose.yml) · [Aturan koneksi PostgreSQL](osc_base/pg_hba.conf)

Hentikan layanan dengan `docker compose -f osc_base/compose.yml down`. Volume data tetap tersedia untuk jalur startup berikutnya.

## Menjalankan REST dan RustFS

Jalankan PostgreSQL dahulu. REST menempati `172.99.6.2:8080` dan RustFS menempati `172.99.6.6:9000` di jaringan `blackbox`. Siapkan secret dan bucket dengan panduan [osc_rest](osc_rest/README.md). Panduan itu juga menjelaskan aktivasi opsional akun platform `root` dan uji ujung-ke-ujung.

## Menjalankan frontend

Frontend menempati `172.99.6.3:3000` di jaringan `blackbox`. Akses browser memakai reverse proxy HTTPS. Panduan frontend mencakup secret sesi, pembaruan basis data yang sudah ada, serta login tenant dan administrator platform. [Panduan osc_site](osc_site/README.md)

## Verifikasi basis data

Jalankan pengujian pada volume baru menggunakan proyek Compose uji. Karena IP database tetap, hentikan proyek basis data lain yang memakai `172.99.6.1` sebelum memulai uji. Perintah `down --volumes` di bawah menghapus volume proyek uji setelah selesai.

```bash
docker compose -f osc_base/compose.yml -p omnisight-base-check up -d --build --wait
OMNISIGHT_DB_TEST_PROJECT=omnisight-base-check PYTHONDONTWRITEBYTECODE=1 \
  python3 -m unittest -v \
  osc_docs.test_flows.test_database_schema \
  osc_docs.test_guard.test_database_isolation
docker compose -f osc_base/compose.yml -p omnisight-base-check down --volumes
```

Uji memeriksa bootstrap, agregasi harian dan bulanan, partisi audit, isolasi recovery HRIS, serta pembatasan sesi dan role runtime. Hasil eksekusi tercatat di [catatan basis data](osc_base/notes/20261216-001.md#verifikasi).

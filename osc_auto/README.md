# Agen dan penjadwal North Axis

Agen Go mengumpulkan metrik sistem dan mengirimkannya ke listener HTTPS REST dengan HMAC-SHA256. Probe monitoring menggunakan allowlist lokal. Biner dapat dibangun untuk Linux dan Windows. Mode layanan memakai systemd di Linux dan Service Control Manager di Windows.

## Telemetri Docker

Siapkan sertifikat TLS listener dan sertifikat CA yang dipercaya agen. Sertifikat server harus memiliki SAN yang sesuai hostname pada URL agen. Berkas yang dipasang sebagai secret perlu dapat dibaca UID 10001 di container.

Aktifkan listener REST dengan master telemetri dan daftarkan agen melalui API tenant dengan `server_id` dari inventaris perusahaan. Simpan nilai `hmac_key` dari respons ke berkas secret khusus agen. Untuk pemasangan native, gunakan berkas itu pada `AGENT_HMAC_KEY_FILE` dan isi `AGENT_ID` dengan ID yang diterbitkan. Setelah rotasi, ganti berkas secret dan restart layanan. [Penerbitan kredensial agen](../osc_rest/README.md#identitas-agen-telemetri)

```bash
export OMNISIGHT_AGENT_ID=agent-example
export OMNISIGHT_AGENT_ENDPOINT=https://nama-host-sertifikat:8443/api/v1/telemetry/ingest
export OMNISIGHT_AGENT_HMAC_FILE="$PWD/osc_docs/secrets/agent-example-hmac"
docker compose -f osc_rest/compose.yml -f osc_rest/compose.telemetry.yml up -d --build --wait
docker compose -f osc_auto/compose.yml up -d --build --wait
```

Hostname harus dapat diresolusikan oleh container agen ke listener REST. PostgreSQL, REST, dan agen menggunakan alamat `172.99.6.1`, `172.99.6.2`, dan `172.99.6.4` pada jaringan `blackbox`.

## Pemeliharaan PostgreSQL

Penjadwal opsional berjalan dalam proses agen dan memanggil `public.run_database_maintenance()` setiap menit. Prosedur mengatur partisi audit dan ringkasan. Secret tersendiri disimpan dalam `osc_docs/secrets/db_maintenance_password`. Setelah container database dibuat ulang agar memuat aturan HBA terbaru, administrator mengaktifkan role melalui soket lokal.

```sql
\password omnisight_maintenance
ALTER ROLE omnisight_maintenance LOGIN;
```

Masukkan isi secret tersebut ke prompt `\password`, lalu aktifkan overlay.

```bash
docker compose -f osc_base/compose.yml up -d --build --wait
docker compose -f osc_auto/compose.yml -f osc_auto/compose.maintenance.yml up -d --build --wait
```

Role hanya memperoleh akses menjalankan prosedur pemeliharaan dan koneksi dari IP agen. Tetapkan jadwal retensi audit sesuai kebijakan data sebelum mengaktifkan penghapusan partisi.

## Verifikasi

Jalankan `go test ./...`, `go vet ./...`, serta build Linux dan Windows dari direktori ini.

Untuk mengulang Test Flight dari root repositori, gunakan proyek PostgreSQL sementara yang namanya berakhiran `-check`. Siapkan perusahaan fixture `QA-AUTO` dan `QA-OTHER`, aktifkan REST dengan sertifikat yang memuat SAN IP `172.99.6.2` dan master khusus lingkungan uji, lalu terbitkan kredensial `flight-agent` untuk server di `QA-AUTO`. Masukkan satu peristiwa `log_activity` untuk perusahaan itu sebelum menyalakan scheduler. Atur `OMNISIGHT_DB_TEST_PROJECT`, `OMNISIGHT_TELEMETRY_CA_FILE`, dan `OMNISIGHT_AGENT_HMAC_FILE` sebelum menjalankan `python3 -m unittest -v osc_docs.test_flows.test_agent_telemetry`. [Uji integrasi](../osc_docs/test_flows/test_agent_telemetry.py)

## Uji layanan native A2 dan A3

Jalankan dari root proyek pada Ubuntu uji yang memakai systemd, tanpa unit osc-agent atau direktori /etc/omnisight. Gunakan biner Linux hasil build dari cmd/omnisight-agent.

```bash
sudo python3 osc_docs/test_flows/native_agent_linux.py /lokasi/osc-agent
```

Skenario memakai HTTPS loopback dan kredensial sementara. Layanan mengirim penanda ke /run/osc-agent/health. Perintah --restart menunggu systemd menjalankan unit kembali. Uninstall normal mempertahankan biner. Uji mencopot unit dan menghapus salinan biner milik uji. Uji menolak instalasi atau direktori state lama. Pengiriman ulang setelah restart harus mempertahankan identitas sampel dan memakai nonce baru.

Untuk memverifikasi boot dari root repositori, gunakan Docker dan Go pada Linux x64. Perintah berikut membangun image uji, membuat disk sementara, lalu me-reboot VM Ubuntu terisolasi. Host tidak di-reboot. KVM dipakai bila tersedia. Tanpa KVM, skrip memakai emulasi perangkat lunak yang belum diuji pada verifikasi ini.

```bash
sh osc_docs/test_flows/linux_vm/verify.sh
```

Periksa hasil `PASS A3 REBOOT`. Uji memeriksa perubahan ID boot, startup otomatis, digest antrean yang disimpan, HTTPS/HMAC, pengiriman sampel terbaru terlebih dahulu dan healthcheck. Kontainer dan disk guest dibuang saat selesai. [Hasil uji](notes/20261218-006.md)

Lihat [uji manual Windows](../osc_docs/test_flows/windows/README.md). Instalasi Windows baru memakai layanan `NorthAxisAgent`, biner `nax-agent.exe` dan akun LocalService. Instalasi lama `OmniSightAgent` tetap dikelola dengan biner asal. Nama layanan Linux tetap `osc-agent.service`. Berikan akses baca ke biner dan kunci, serta akses tulis ke direktori penanda. Jalankan --restart untuk menunggu transisi berhenti lalu berjalan melalui SCM.

## A2.1 — perpindahan listener metrik

Gunakan satu nama DNS stabil apabila hanya IP yang berubah. Koneksi yang sudah terbuka dapat tetap memakai IP lama sampai terputus. Untuk dua listener, siapkan sertifikat tepercaya dengan SAN masing-masing dan backend yang berbagi master telemetri, registry agen, penyimpanan sampel dan nonce. Deploy REST A2.1 lebih dahulu agar sampel yang tertunda tidak menggantikan status terbaru. Identitas agen tidak perlu diterbitkan ulang untuk pergantian listener pada backend yang sama.

1. Catat rencana administrator melalui [API MS01](../osc_rest/README.md#a21--audit-perpindahan-endpoint). Tetapkan URL hanya melalui konfigurasi lokal yang dilindungi administrator.
2. Isi URL penuh sampai path ingest pada konfigurasi layanan. Contoh berikut memakai nama ilustrasi.

```ini
BACKEND_TELEMETRY_URL=https://utama.example.org:8443/api/v1/telemetry/ingest
BACKEND_TELEMETRY_BACKUP_URL=https://cadangan.example.org:8443/api/v1/telemetry/ingest
```

3. Di Linux, simpan pada /etc/omnisight/agent.env dan jalankan `sudo /usr/local/bin/osc-agent --restart`. Di Windows, perbarui dua entri pada nilai Environment bertipe REG_MULTI_SZ di HKLM\\SYSTEM\\CurrentControlSet\\Services\\NorthAxisAgent. Pertahankan entri lain dan jalankan `.\\nax-agent.exe --restart` sebagai Administrator. Untuk Compose, gunakan `OMNISIGHT_AGENT_ENDPOINT` dan `OMNISIGHT_AGENT_BACKUP_ENDPOINT` pada berkas environment lokal. Terapkan ulang layanan menggunakan semua overlay yang sedang dipakai. Cadangan bersifat opsional.
4. Periksa label Utama atau Cadangan beserta waktu sampel pada Telemetri. Untuk membatalkan perpindahan manual, kembalikan konfigurasi sebelumnya dan restart. Perubahan otomatis antardua URL yang sudah dikonfigurasi tidak memerlukan restart.

Setiap siklus metrik mencoba utama. Gangguan jaringan atau HTTP 5xx memicu percobaan cadangan. HTTP 429 pada utama memicu retry ke utama. Agen menolak redirect, kredensial dalam URL, query dan fragmen. Kegagalan verifikasi sertifikat atau HTTP 401/403 tidak memicu perpindahan. Probe monitoring dan scheduler tetap memakai jalur semula.

## A3.2 · Antrean telemetri sistem

Tetapkan `AGENT_BUFFER_DIR` ke direktori absolut privat milik satu layanan. Compose menggunakan volume `agent_buffer` di `/var/lib/osc-agent`. Unit systemd baru memakai `StateDirectory=osc-agent`. Pada Windows gunakan folder state dengan hak tulis terbatas ke akun layanan dan administrator. Tanpa pengaturan ini antrean hanya berada di memori dan hilang ketika proses berhenti.

Ketika kedua jalur gagal sementara, agen menyimpan metrik sistem hingga 24 jam. Batasnya 86.400 sampel dan 32 MiB untuk data antrean terenkode, mana yang tercapai lebih dulu. Pada interval 10 detik, 24 jam mewakili 8.640 sampel jika ukurannya mencukupi. Rekaman tertua dibuang saat batas tercapai. Rekaman berusia 24 jam atau lebih dibuang saat pemeriksaan antrean. Data tetap dapat kedaluwarsa selama pemulihan. Hasil probe monitor memakai jalur terpisah.

Agen menulis rekaman AES-256-GCM ke `telemetry-v1.queue` dan bagian bernomor sepuluh digit. Setiap bagian baru dibatasi 128 sampel dan 1 MiB. Sisakan ruang untuk satu berkas sementara serta alokasi sistem berkas. Snapshot A3.1 lama juga terbaca. Rotasi kunci atau perubahan ID membuat antrean lama tidak terbaca. Sinkronkan jam sistem.

Perbarui REST lebih dulu. Setelah sampel langsung berhasil, agen mengirim ulang hingga 16 sampel tertua dalam tiga detik per siklus, dengan `sample_id` asli dan nonce baru. Pada interval 10 detik, 8.640 sampel memerlukan sekurangnya sekitar 90 menit bila tiap siklus dapat memproses 16 sampel. `queue_depth` melaporkan jumlah sebelum pengiriman ulang. Saat offline, tampilan hanya memuat laporan terakhir. `last_sync_at` adalah waktu server menerima sampel langsung terakhir.

Uji tanpa mengganggu listener produksi dengan [skenario Linux](../osc_docs/test_flows/native_agent_linux.py) atau [paket Windows](../osc_docs/test_flows/windows/README.md).

### Instalasi permanen Windows A3.3

Gunakan [panduan Setup-Agent](packaging/windows/README.md) dan [ZIP instalasi](../osc_docs/windows/NorthAxisAgent-A3.3-Setup-Windows-x64.zip). Paket uji Test-Agent tetap terpisah. Verifikasi status setelah pemasangan dan setelah reboot. Pertahankan paket asal untuk uninstall.

A3.3 melaporkan versi, mode eksekusi dan origin HTTPS pada sampel langsung. Installer Windows menandai pemasangan baru dan upgrade dari A3.2. Riwayat sebelumnya hanya tersedia bila pernah dicatat di server. Gunakan SetEndpoints secara lokal untuk menerapkan rencana endpoint yang disetujui.

# NorthAxisAgent A3.6 untuk Linux x64

Gunakan mesin systemd dengan LoadCredential dan direktori ekstraksi khusus administrator. Cocokkan SHA-256 ZIP dengan nilai di Manajemen Agen. Paket belum ditandatangani. Daftarkan agen dan simpan kunci di lokasi aman sebelum menjalankan perintah berikut dengan ID dan endpoint perusahaan Anda.

~~~bash
sha256sum -c SHA256SUMS.txt
sudo bash setup-agent.sh install linux-01 /root/hmac_key https://host.example.org/api/v1/telemetry/ingest
sudo bash setup-agent.sh status
~~~

Tambahkan URL HTTPS cadangan sebagai argumen terakhir bila tersedia. Tunggu pengiriman pertama sebelum memeriksa status. Jika startup gagal setelah pemasangan, periksa log systemd dan konfigurasi di /etc/omnisight.

Untuk melepas layanan gunakan `sudo bash setup-agent.sh uninstall`. Pelaporan penghapusan memerlukan koneksi dan sampel instalasi yang sudah diterima. Kunci asal, kredensial server, dan antrean terenkripsi di /var/lib/private/osc-agent dipertahankan. Sebelum instalasi ulang, tinjau dan arsipkan direktori state lama beserta tautan /var/lib/osc-agent.

## Upgrade Dari A3.5

Gunakan instalasi systemd dari paket A3.5 yang aktif dan enabled. Ekstrak paket baru ke direktori terpisah yang hanya dapat diubah administrator, lalu verifikasi ZIP dan SHA256SUMS.txt. Jalankan `sudo bash setup-agent.sh upgrade`. Layanan berhenti sebentar. Jika startup gagal, skrip mencoba memulihkan biner dan konfigurasi lama. Kunci dan antrean tetap di tempat semula. Setelah siklus berikutnya jalankan `sudo bash setup-agent.sh status` untuk memeriksa versi dan pengiriman.

## Diagnostik Lokal

Jalankan `sudo bash setup-agent.sh diagnose` setelah pemasangan atau upgrade A3.6. Periksa status layanan, penanda pengiriman, sumber atau status waktu, validasi TLS, masa berlaku sertifikat dan respons HEAD untuk setiap jalur terkonfigurasi. Pemeriksaan tidak memuat kunci HMAC maupun mengubah waktu, layanan atau konfigurasi. Hasil hanya berlaku dari konteks pengguna yang menjalankan pemeriksaan.

HTTP 405 berarti metode HEAD ditolak. Pastikan POST diterima melalui status dan waktu sinkronisasi di server. Selisih dari header Date adalah perkiraan terhadap server atau proxy yang menjawab. Selisih absolut mulai 10 detik dan sisa masa berlaku sertifikat kurang dari 30 hari memicu peringatan. Pemeriksaan kedua alamat tidak membuktikan perpindahan otomatis saat gangguan.

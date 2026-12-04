# MP-AG02-BE · Sinkronisasi laporan kerja ke Directus

## Objektif

Mengirim laporan lokal yang telah terdaftar di `trx_directus_sync_queue` ke koleksi Directus milik perusahaan pada `trx_ai_work_log`.

## Scope/Keputusan

- Worker aktif saat layanan Rust dimulai dengan `AG02_TOKEN_KEY` berupa kunci acak 32 byte dalam Base64 standar. Pasok melalui pengelola rahasia. Kolom `static_token_enc` menyimpan Base64 standar dari nonce 12 byte, ciphertext AES-256-GCM, dan tag 16 byte secara berurutan. Gunakan nonce unik untuk setiap enkripsi dengan kunci yang sama dan AAD kosong.
- Isi `AG02_DIRECTUS_ALLOWED_URLS` dengan URL dasar HTTPS yang diizinkan, dipisahkan koma. Worker memilih konfigurasi aktif terbaru milik perusahaan. Token memerlukan akses baca, buat, dan ubah pada koleksi tersebut.
- Pasang direktori laporan sebagai volume baca-saja di `AG02_NOTE_DIR` (bawaan `osc_note` relatif terhadap direktori kerja backend). Nilai `doc_path` pada basis data mengikuti pola `osc_note/YYYYMMDD-XXX.md`. Ukuran maksimum per laporan 512 KiB, dengan pengodean UTF-8.
- Awali laporan dengan objek JSON tersendiri atau blok kode Markdown berlabel `json` pada awal berkas. Koleksi CMS memerlukan kolom `id` yang menerima UUID dari klien, `filename` berupa string, `markdown` berupa teks, dan `metadata` berupa JSON.

## Hasil Eksekusi

Worker mengunci baris antrean dan laporan selama pengiriman. Worker menyimpan ID CMS dan status `SYNCED` dalam satu transaksi setelah mendapat konfirmasi ID dari CMS. Jika proses terputus setelah unggah, percobaan berikutnya mencari ID yang sama. Saat gagal, worker menyimpan alasan ringkas pada `last_error_msg` dan menjadwalkan ulang dengan jeda 2, 4, 8 detik dan seterusnya hingga maksimum satu jam.
- GET /api/v1/ag/work-log menampilkan registri beserta status antrean dan izin eksekusi. Parameter page dimulai dari nol.
- GET /api/v1/ag/work-log/{log_id} membaca dokumen berdasarkan registri perusahaan dengan izin READ.
- POST /api/v1/ag/work-log/queue/{queue_id}/force-sync memerlukan izin EXECUTE dan menjadwalkan entri PENDING atau FAILED agar dapat segera diambil worker. HTTP 202 menandakan permintaan diterima.

## Status Verifikasi

- `passed` — kompilasi backend dan pengujian unit Rust, termasuk parser JSON dengan Markdown CRLF.
- `passed` — uji integrasi Rust dengan PostgreSQL 18.7 dan Directus 11 sementara. Worker menjadwalkan ulang setelah token ditolak, lalu berhasil mengunggah dan memperbarui dokumen dengan ID yang sama. Pembacaan balik dari CMS mengonfirmasi metadata JSON dan Markdown CRLF tetap utuh.
- `not run` — berkas `osc_docs/test_flows/AG02-F.py` belum tersedia.

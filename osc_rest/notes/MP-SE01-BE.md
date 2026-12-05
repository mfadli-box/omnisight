# MP-SE01-BE — Vault dan bastion SSH

## Objektif

Memberi operator yang memiliki izin `SE01.EXECUTE` akses ke terminal SSH milik perusahaannya dan menyediakan rekaman yang dapat diperiksa kembali.

## Scope/Keputusan

- Backend memakai vault AES-256-GCM yang sudah ada. Daftar kredensial menyertakan `credential_id` untuk pemilihan target. Respons hanya memuat metadata. Middleware audit melewatkan isi permintaan penyimpanan kredensial.
- Skema proyek menyediakan `log_pam_access` untuk peristiwa sesi dan `trx_pam_session.recording_file_path` untuk lokasi rekaman. Keduanya menjalankan fungsi yang disebut `log_pam_session` dan `session_recording_path` dalam micro-prompt.
- Untuk Docker, gabungkan `docker-compose.yml` dengan `osc_rest/compose.se01.yml`. Isi `PAM_SSH_HOST_PINS` dengan objek JSON yang memetakan UUID perusahaan ke pasangan `IP:port` dan sidik jari OpenSSH `SHA256` yang sudah diverifikasi operator. Gunakan bentuk `[IPv6]:port` untuk alamat IPv6. Bucket pada `RUSTFS_BUCKET` harus sudah tersedia. Backend menggunakan konfigurasi RustFS dan `PAM_ENCRYPTION_KEY` milik layanan.
- Jika sebuah kredensial berisi kunci privat dan password sekaligus, password dipakai sebagai frasa sandi kunci. Kredensial SSH yang hanya berisi password memakai autentikasi password.

## Hasil Eksekusi

Klien backend dapat membuka `GET /ws/v1/pam/ssh?credential_id=<uuid>` dengan header Bearer. Untuk browser, BFF dapat meminta tiket melalui `POST /api/v1/pam/ssh/ticket` dengan JSON `{"credential_id":"<uuid>"}`. Browser membuka `/api/v1/pam/ssh/tunnel` dengan subprotokol `pam.ssh.v1` dan `ticket.<uuid>`. Tiket berlaku 30 detik, sekali pakai, dan terikat ke instans backend penerbit. Backend memeriksa ulang sesi dan izin saat tiket ditukar. Terminal menerima teks atau byte dan mengirim keluaran sebagai frame biner.

Backend mencatat sesi sebelum meminta shell. Setiap arah aliran memiliki objek RustFS bernomor urut di bawah `pam/<company_id>/<session_id>/`. Untuk membaca ulang, urutkan objek secara leksikografis, buka amplop AES-256-GCM dengan object key lengkap sebagai AAD, lalu dekode Base64. Label `in`, `out`, dan `err` membedakan arah. Penanda `start` dan `end` membatasi rekaman lengkap. Sesi terputus dapat meninggalkan penanda `interrupted` atau urutan yang belum lengkap.

Backend menunggu konfirmasi penyimpanan sebelum meneruskan byte. Jika penyimpanan gagal, backend menutup koneksi dan menandai audit `INTERRUPTED`. Finalisasi PostgreSQL menggunakan transaksi dan dapat diulang selama proses backend berjalan. Jika proses dihentikan paksa, baris sesi dapat tetap aktif dan rekaman dapat berakhir tanpa penanda penutup.

## Status Verifikasi

- `passed` — Kompilasi backend dan unit test pustaka Rust. Sebanyak 19 pengujian lulus dan 6 pengujian bertanda `ignored` dilewati.
- `passed` — `osc_docs/test_guard/SE01-G.py` menguji izin, pemisahan perusahaan, redaksi respons, dan keunikan ciphertext untuk dua penyimpanan password yang sama.
- `passed` — Uji integrasi sesi SSH dengan kunci privat dan password, koneksi WebSocket langsung dan bertiket, penolakan penggunaan ulang tiket dan penolakan host yang belum disetujui.
- `passed` — Rekaman pada RustFS didekripsi dan dibandingkan byte demi byte dengan input dan output SSH. Pemeriksaan PostgreSQL menemukan status sambung dan putus serta lokasi objek sesi. Saat RustFS uji dijeda, koneksi berhenti dan audit mencatat `INTERRUPTED`.
- `passed` — Docker Compose menerima konfigurasi gabungan untuk SE01.
- `not run` — Antarmuka browser ujung-ke-ujung. Jalur tiket browser diuji menggunakan klien WebSocket.

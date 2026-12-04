# MP-CT01-QA

## Objektif
Menyediakan dan menjalankan pengujian deployment stack CT01 dan pencegahan injeksi perintah.

## Scope/Keputusan
Pengujian deployment menggunakan uji lifecycle backend dengan Docker khusus pengujian dan image lokal yang tetap berjalan. Pengujian guard menjalankan validator Compose backend dan memeriksa penolakan payload melalui API dengan izin EXECUTE pada lingkungan terisolasi. Pengujian integrasi hanya aktif dengan variabel lingkungan yang dinyatakan eksplisit.

## Hasil Eksekusi
Skrip `test_flows/CT01-F.py` dan `test_guard/CT01-G.py` tersedia. `python3 -m unittest -v osc_docs/test_flows/CT01-F.py osc_docs/test_guard/CT01-G.py` menjalankan tiga pengujian: satu lulus dan dua dilewati. Validator Compose backend lulus; deployment dan pengujian payload API dilewati karena lingkungan pengujian belum dikonfigurasi. Akses Docker socket ditolak pada pemeriksaan `docker version`.

## Status Verifikasi
- Validator Compose: **passed**.
- Deployment dan penolakan payload melalui API: **not run**; kriteria deployment sukses dan proteksi injeksi 100% belum terbukti.
- Untuk deployment, siapkan daemon terisolasi, image lokal yang tetap berjalan, `CT01_DISPOSABLE_DOCKER=yes`, dan `CT01_TEST_IMAGE`. Uji membuat dan menghapus container serta network milik stack uji.
- Untuk guard API, siapkan layanan terisolasi, `CT01_DISPOSABLE_API=yes`, `CT01_TEST_BASE_URL`, dan `CT01_TEST_TOKEN` dengan izin EXECUTE. Jangan menyimpan token di repositori.

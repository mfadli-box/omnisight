# MP-AM02-QA — Pengujian rak dan daya

## Objektif

Memverifikasi batas rak 42U, penolakan benturan penempatan, dan indikator daya yang melebihi kapasitas PDU.

## Scope/Keputusan

Suite `osc_docs/test_flows/AM02-F.py` menjalankan uji batas Rust dan uji integrasi API `am02_racks` yang telah tersedia. Uji integrasi membuat data dan hanya dijalankan pada database uji terisolasi yang telah memiliki seed dan grant AM02. Siapkan `AM02_TEST_DATABASE_URL` melalui lingkungan tanpa menyimpan kredensial dalam repositori, serta tetapkan `AM02_DISPOSABLE_DATABASE=yes` untuk mengaktifkannya.

Uji integrasi memeriksa batas U42, benturan dan penempatan serentak, pemindahan dan penghapusan, 42 slot, serta total 420 W dan `power_over_capacity` pada kapasitas 400 W.

## Hasil Eksekusi

`python3 -m unittest -v osc_docs/test_flows/AM02-F.py`: satu uji batas lulus dan satu uji integrasi dilewati karena database uji tidak dikonfigurasi.

## Status Verifikasi

- `passed` — uji unit batas posisi dan tinggi rak.
- `not run` — uji integrasi benturan dan daya; memerlukan database uji terisolasi. Keberhasilan suite dengan satu uji dilewati tidak membuktikan kedua kriteria integrasi.

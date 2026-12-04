# MP-CT02-QA

## Objektif
Menguji streaming WebSocket terminal CT02 dan audit perintah berbahaya.

## Scope/Keputusan
Suite menguji empat sesi paralel dengan 20 perintah per sesi, klasifikasi input terfragmentasi, registrasi pengujian backend, dan audit database untuk `rm -rf`, `mkfs`, serta perintah biasa. Pengujian integrasi hanya dijalankan pada lingkungan yang secara eksplisit ditandai terisolasi; path penghapusan acak dan `mkfs --help` digunakan sebagai input uji.

## Hasil Eksekusi
`python3 -m unittest -v osc_docs/test_flows/CT02-F.py osc_docs/test_guard/CT02-G.py`: empat pengujian, satu lulus, satu gagal, dua dilewati. Klasifikasi lulus ketika dikompilasi terpisah dengan `rustc --test`. Pengujian registrasi gagal karena `cargo test` menjalankan nol tes yang cocok; ini tidak membuktikan klasifikasi terhubung ke backend. Pemeriksaan sumber juga belum menemukan rute WebSocket CT02 maupun penulisan audit pada backend.

## Status Verifikasi
- Klasifikasi terpisah: **passed**; integrasi klasifikasi backend gagal karena tes tidak terdaftar.
- Streaming TTY dan audit database: **not run**; kriteria penerimaan belum terbukti.
- Untuk integrasi siapkan container dan database uji khusus, layanan CT02, `websocket-client`, `psql`, `CT02_DISPOSABLE_ENV=yes`, `CT02_TEST_WS_BASE` (origin ws/wss), `CT02_TEST_CONTAINER` (ID container), dan `CT02_TEST_DATABASE_URL`. Bila diperlukan, berikan `CT02_TEST_TOKEN` atau `CT02_TEST_COOKIE` melalui environment, bukan repositori. Suite mengirim perintah ke container dan menulis audit; jangan gunakan lingkungan produksi.

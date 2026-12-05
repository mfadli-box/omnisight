# MP-AM01-QA — Depresiasi aset dan vault akun merchant

## Objektif

Menguji depresiasi straight line dan perlindungan password akun merchant AM01.

## Scope/Keputusan

- `osc_docs/test_flows/AM01-F.py` menjalankan unit test Rust pada formula produksi: tanggal sebelum pembelian, awal, pertengahan, akhir dan sesudah umur aset, pembulatan serta umur tidak valid.
- Unit test vault bersama memeriksa nonce acak, dekripsi, penolakan perubahan ciphertext dan scope terautentikasi. Implementasi menggunakan AES-256-GCM dengan kunci 32 byte; unit test ini tidak membuktikan penyimpanan akun merchant di database.
- Integrasi menjalankan `osc_rest/tests/am01_inventory.rs`, termasuk nilai residu aset, penyimpanan ciphertext, redaksi daftar, izin reveal dan pengembalian password. Jalankan hanya pada database uji yang dapat dibuang, dengan seed dan grant AM01 sesuai fixture Rust, melalui `AM01_DISPOSABLE_DATABASE=yes AM01_TEST_DATABASE_URL=<dsn-uji> python3 -m unittest osc_docs/test_flows/AM01-F.py -v`. Fixture membuat data dan tidak membersihkannya. Jangan gunakan database produksi.
- Integrasi tersebut belum melakukan dekripsi independen AES-GCM atau pengujian perubahan ciphertext dan AAD pada baris merchant; keamanan penyimpanan end-to-end belum sepenuhnya terbukti.

## Hasil Eksekusi

`python3 -m unittest osc_docs/test_flows/AM01-F.py -v`: dua pengujian unit lulus; satu pengujian integrasi dilewati karena database uji tidak dikonfigurasi.

## Status Verifikasi

- `passed` — Unit test formula depresiasi dan vault bersama.
- `not run` — Integrasi database AM01 serta verifikasi independen ciphertext akun merchant. Kriteria penerimaan end-to-end belum terbukti.

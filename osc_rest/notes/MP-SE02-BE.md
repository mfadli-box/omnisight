# MP-SE02-BE — WAF dan kolektor SIEM

## Objektif

Memblokir pola SQLi, XSS, dan XXE pada permintaan HTTP serta menerima peristiwa Wazuh dan Syslog melalui API.

## Scope/Keputusan

WAF memeriksa nilai query yang sudah didekode dan body JSON, form, XML, atau teks hingga 512 KiB. Field kredensial tetap mengikuti pengecualian yang sudah digunakan pada alur autentikasi. Body khusus endpoint kolektor diperlakukan sebagai data peristiwa agar bukti serangan dapat dikirim. Query endpoint tersebut tetap diperiksa.

Kolom audit merekam alamat IP peer TCP, rute, jenis ancaman, dan penanda pola. Di balik proxy, alamat ini adalah IP proxy. Pasangan jenis ancaman dan penanda membedakan pola. Penanda lama `signature matched` untuk `XXE_ATTEMPT` berarti deklarasi DOCTYPE, dan untuk `XSS_ATTEMPT` berarti pembuka tag script. Jika penulisan audit gagal, middleware tetap memblokir permintaan dan mencatat peringatan operasional.

## Hasil Eksekusi

`POST /api/v1/se/siem/ingest` menerima satu objek JSON per permintaan. Tabel tujuan bersifat global. Endpoint memerlukan token Bearer untuk peran `SUPERADMIN` dengan izin `SE02.CREATE`.

| Sumber | Field wajib | Pemetaan |
| --- | --- | --- |
| Wazuh | `agent.id`, `rule.id`, `rule.level`, `rule.description`, `full_log` | ID berupa string. Level berupa bilangan bulat 0–16. |
| Syslog | `hostname`, `facility`, `severity`, `message` | Forwarder mengirim JSON. Facility 0–23 dan severity 0–7 membentuk `syslog.<facility>.<severity>`. Kolom level menyimpan severity asli. |

Server mengembalikan HTTP 201 setelah INSERT berhasil. Batas body 128 KiB, isi log 64 KiB dan deskripsi 4 KiB. Ukuran ID maksimal 50 karakter ASCII. `agent_id`, `rule_id`, dan `rule_level` tetap dapat digunakan untuk pencarian.

Pasangkan `osc_rest/compose.se02.yml` dengan Compose utama dan sediakan `SIEM_ENCRYPTION_KEY` berupa kunci acak 32 byte dalam Base64 melalui lingkungan deployment. Tanpa kunci, ingest mengembalikan HTTP 503. Backend mengenkripsi `rule_description` dan `full_log` dengan AES-256-GCM. Format kolom adalah `v1:<Base64(nonce 12 byte || ciphertext dan tag)>`. AAD menggunakan `siem/<id>/<nama_kolom>` dengan UUID baris. Simpan kunci lama selama data terkait masih diperlukan.

## Status Verifikasi

- `passed` — Cargo check, build biner, dan pengujian pustaka Rust. Sebanyak 19 uji lulus dan 6 bertanda ignored.
- `passed` — Kedua uji SE02-G lulus pada PostgreSQL Docker sementara, mencakup respons 403, redaksi audit, permintaan normal, dan pembatasan akses feed.
- `passed` — Uji integrasi tambahan dengan fixture Wazuh dan Syslog memverifikasi penolakan tanpa otorisasi, penolakan severity di luar rentang, dua INSERT, dan dekripsi isi log. Permintaan dengan pola SQLi menghasilkan 403 beserta alamat IP peer dan label pola di PostgreSQL.
- `not run` — Pengiriman langsung dari instalasi Wazuh atau daemon Syslog eksternal.

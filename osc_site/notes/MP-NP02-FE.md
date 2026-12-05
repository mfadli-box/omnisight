# MP-NP02-FE — Kisi alokasi IP

## Objektif

Menampilkan 256 alamat IPv4 per subnet /24 pada halaman `/np/ipam` dan membuka rincian perangkat dari setiap sel.

## Scope/Keputusan

Pemilihan perusahaan dan area mengikuti konteks dashboard. Filter toko menyorot alamat yang ditetapkan ke toko tersebut. Alamat jaringan, gateway, dan broadcast dicadangkan. DHCP dinamis dan alokasi usang tetap dihitung sebagai alamat terpakai.

Backend menyediakan endpoint per subnet. Untuk mengisi pemilih, pasang variabel lingkungan `IPAM_SUBNET_IDS` pada proses atau kontainer `osc_site` dengan nilai berupa daftar `dat_ip_subnet.subnet_id` yang dipisahkan koma. Jika memakai Compose, sertakan variabel itu pada bagian `environment` layanan `osc_site` melalui override deployment. BFF meminta metadata setiap ID dengan sesi pengguna dan scope aktif. Pengguna memilih berdasarkan CIDR. Daftar kosong menghasilkan tampilan kosong.

## Hasil Eksekusi

Kisi hijau, biru, dan merah membedakan alamat bebas, dialokasikan, dan dicadangkan atau konflik. Dialog menampilkan status, MAC, hostname, serta nama server dan toko jika lookup tersedia. Pengguna dengan izin CREATE dapat mengalokasikan atau mencadangkan alamat bebas. Izin UPDATE diperlukan untuk melepaskan alokasi. Konflik klaim HTTP 409 menghasilkan pesan dan pembacaan ulang alokasi. Endpoint alokasi saat ini tidak menyertakan riwayat konflik dari tabel audit.

## Status Verifikasi

- `passed` — pemeriksaan TypeScript dan build produksi Next.js mencantumkan halaman serta BFF NP02.
- `passed` — Chromium pada viewport 390 × 844 dengan backend simulasi memverifikasi 256 sel, alamat khusus, MAC, hostname, nama server dan toko, penutupan dengan Escape, serta reservasi dan pelepasan IP melalui BFF.
- `not run` — integrasi ujung ke ujung dengan backend Rust dan data tenant nyata.

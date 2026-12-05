# MP-AM01-AG

Implementasi dan status verifikasi dicatat pada [20261205-001.md](20261205-001.md).
# Catatan kerja 2026-12-05 — MP-AM01-AG

## Objektif
Menyediakan audit inventaris hardware, perangkat lunak, dan status lisensi OS pada agen Go untuk Linux dan Windows.

## Scope/Keputusan
- Linux membaca serial motherboard dan versi BIOS dari sysfs, slot RAM dari tabel SMBIOS bila dapat dibaca, model/serial disk dari sysfs, serta paket dari dpkg atau rpm.
- Windows membaca SMBIOS, disk, dan lisensi melalui CIM; daftar aplikasi berasal dari registry uninstall.
- CLI lokal --audit-assets menghasilkan JSON. Kunci lisensi lengkap tidak dikeluarkan; hanya lima karakter PartialProductKey dari Windows beserta status lisensi.
- Bidang yang memerlukan izin tambahan ditandai dalam unavailable. Agen tidak menaikkan hak akses secara otomatis.

## Hasil Eksekusi
- Paket internal/asset dan opsi CLI lokal telah ditambahkan.
- Serial placeholder dari firmware disaring agar tidak dianggap identitas valid.
- Akurasi 100% pada semua host belum dapat dijamin: kualitas firmware, keterbatasan izin sysfs, dan aplikasi yang tidak mendaftarkan uninstall entry dapat membatasi hasil.

## Status Verifikasi
- passed: uji paket internal/asset pada Linux.
- passed: seluruh uji Go pada osc_auto, dijalankan dengan akses port loopback untuk httptest.
- passed: kompilasi silang agen lengkap untuk Windows amd64.
- not run: audit langsung pada host Windows fisik dan perangkat SMBIOS yang tabelnya hanya dapat dibaca dengan izin khusus.

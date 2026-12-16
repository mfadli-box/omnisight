"use client";

import { ApiError, apiClient } from "@/lib/api-client";

export const nginxPath = "gateway/nginx";

export function nginxRequest(companyId: string, path: string, method: "POST" | "PUT" | "DELETE", body?: object) {
  return apiClient<unknown>(`${nginxPath}/${path}`, {
    method,
    headers: { "X-Company-ID": companyId, ...(body ? { "Content-Type": "application/json" } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  });
}

export function nginxError(error: unknown, action: "list" | "host" | "ssl" | "engine") {
  if (error instanceof ApiError) {
    if (error.status === 401) return "Sesi berakhir. Masuk kembali.";
    if (error.status === 403) return "Periksa izin NM01 dan persetujuan operator untuk domain serta upstream.";
    if (error.status === 404) return "Host atau endpoint tidak ditemukan.";
    if (error.status === 409) return "Domain mungkin sudah terdaftar, TLS belum siap, atau Nginx sedang memproses perubahan lain.";
    if (error.status === 422 && error.code === "nginx_config_rejected") return "Nginx menolak konfigurasi.";
    if (error.status === 400 || error.status === 422) return "Periksa isian konfigurasi host.";
    if (error.code === "acme_failed") return "Certbot gagal memproses sertifikat. Periksa DNS dan jalur HTTP-01.";
    if (error.status === 504) return action === "ssl"
      ? "Batas tunggu tercapai. Muat ulang daftar sertifikat untuk memeriksa hasil."
      : "Batas tunggu tercapai. Periksa hasil operasi sebelum mencoba lagi.";
    if (error.status === 503) return "Nginx atau koneksi ke backend sedang tidak tersedia.";
  }
  return { list: "Daftar host gagal dimuat.", host: "Perubahan host gagal diterapkan.", ssl: "Sertifikat gagal diproses.", engine: "Operasi Nginx gagal." }[action];
}

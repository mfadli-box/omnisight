import { z } from "zod";

export const loginSchema = z.object({
  company_id: z.guid("Pilih perusahaan yang tersedia."),
  username: z.string().min(3, "Nama pengguna minimal 3 karakter.").max(256).refine((value) => value.trim().length >= 3, "Nama pengguna minimal 3 karakter."),
  password: z.string().min(6, "Kata sandi minimal 6 karakter.").max(1024),
  recovery_password: z.string().max(1024),
});

export const mfaSchema = z.object({
  code: z.string().regex(/^\d{6}$/, "Masukkan kode autentikasi 6 digit."),
});

export type LoginValues = z.infer<typeof loginSchema>;
export type MfaValues = z.infer<typeof mfaSchema>;

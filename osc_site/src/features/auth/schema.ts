import { z } from "zod";

export const loginSchema = z.object({
  company_id: z.union([z.guid(), z.literal("")]),
  companyCode: z.string().trim().regex(/^[a-z0-9._-]{0,64}$/i, "Kode perusahaan tidak valid."),
  username: z.string().trim().min(1, "Masukkan nama pengguna.").max(256),
  password: z.string().min(1, "Masukkan kata sandi.").max(1024),
}).refine(({ company_id, companyCode }) => company_id || companyCode, {
  path: ["companyCode"], message: "Pilih perusahaan atau masukkan kodenya.",
});

export const mfaSchema = z.object({
  code: z.string().regex(/^\d{6}$/, "Masukkan kode autentikasi 6 digit."),
});

export type LoginValues = z.infer<typeof loginSchema>;
export type MfaValues = z.infer<typeof mfaSchema>;

import { z } from "zod";

export const toolSchema = z.object({ tool_id: z.guid(), company_id: z.guid(), tool_name: z.string(), endpoint_url: z.string(), auth_type: z.enum(["none", "bearer", "api_key"]), is_active: z.boolean(), rate_limit_per_min: z.number() });
export const logSchema = z.object({ log_id: z.guid(), tool_id: z.guid(), user_id: z.guid(), request_payload: z.unknown(), response_status: z.number().nullable(), duration_ms: z.number().nullable(), created_at: z.iso.datetime({ offset: true }) });
export const pageSchema = <T extends z.ZodType>(item: T) => z.object({ items: z.array(item), total: z.number(), page: z.number(), page_size: z.number() });
export const registrationSchema = z.object({
  endpoint_url: z.string().trim().url().refine((value) => { try { const url = new URL(value); return url.protocol === "https:" && !url.username && !url.password && !url.search && !url.hash && (!url.port || url.port === "443"); } catch { return false; } }, "Gunakan URL HTTPS tanpa kredensial, query, atau fragmen."),
  auth_type: z.enum(["none", "bearer", "api_key"]),
  api_key: z.string(),
  rate_limit_per_min: z.coerce.number<number>().int().min(1).max(60),
}).superRefine((value, context) => { if (value.auth_type !== "none" && !/^[!-~]{1,1024}$/.test(value.api_key)) context.addIssue({ code: "custom", path: ["api_key"], message: "Kunci wajib diisi dengan karakter ASCII tanpa spasi." }); });
export type Tool = z.infer<typeof toolSchema>;
export type Log = z.infer<typeof logSchema>;

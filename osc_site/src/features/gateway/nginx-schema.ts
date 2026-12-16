import { z } from "zod";

const domainLabel = /^[a-z\d](?:[a-z\d-]{0,61}[a-z\d])?$/i;
function domainName(value: string) {
  const labels = value.split(".");
  return value.length <= 253 && labels.length > 1 && labels.every((label) => domainLabel.test(label))
    && /[a-z]/i.test(labels.at(-1) ?? "");
}

function parsedUpstream(value: string) {
  if (value.length > 2048 || !/^[\w:/.[\]~\-]+$/.test(value) || !/^https?:\/\//.test(value)) return null;
  try {
    const url = new URL(value);
    if (!url.hostname || url.port === "0" || (url.protocol === "https:" && !domainName(url.hostname))) return null;
    return url;
  } catch {
    return null;
  }
}

const path = z.string().trim().regex(/^\/[a-z\d/._~\-]*$/i, "Gunakan path tanpa query atau fragmen.");
export const proxyHostFormSchema = z.object({
  domain_name: z.string().trim().toLowerCase().refine(domainName, "Masukkan nama domain lengkap."),
  scheme: z.enum(["http", "https"]),
  hostname: z.string().trim().refine((value) =>
    /^[a-z\d.\-]+$/i.test(value) || /^\[[a-f\d:.]+\]$/i.test(value), "Masukkan IP atau hostname yang valid."),
  port: z.string().trim().refine((value) => value === "" || (/^\d{1,5}$/.test(value) && +value >= 1 && +value <= 65535), "Port harus antara 1 dan 65535."),
  path,
  pool: z.string(),
  ssl_enabled: z.boolean(),
  is_active: z.boolean(),
}).superRefine((input, context) => {
  const primary = parsedUpstream(upstreamUrl(input));
  if (!primary) context.addIssue({ code: "custom", path: ["hostname"], message: "Tujuan upstream tidak valid. HTTPS memerlukan nama domain." });
  const members = poolUrls(input.pool);
  if (members.length > 16) context.addIssue({ code: "custom", path: ["pool"], message: "Tambahkan maksimal 16 upstream." });
  const seen = new Set(primary ? [primary.origin] : []);
  for (const member of members) {
    const url = parsedUpstream(member);
    if (!url || (primary && (url.protocol !== primary.protocol || url.pathname !== primary.pathname)) || seen.has(url.origin)) {
      context.addIssue({ code: "custom", path: ["pool"], message: "Gunakan origin yang unik dengan skema dan path yang sama seperti upstream utama." });
      break;
    }
    seen.add(url.origin);
  }
});

export type ProxyHostForm = z.infer<typeof proxyHostFormSchema>;
export function upstreamUrl(value: ProxyHostForm) {
  return `${value.scheme}://${value.hostname}${value.port ? `:${value.port}` : ""}${value.path}`;
}

export function poolUrls(value: string) {
  return value.split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
}

export const proxyHostSchema = z.object({
  host_id: z.guid(), company_id: z.guid(), domain_name: z.string(), upstream_url: z.string(),
  upstreams: z.array(z.string()), ssl_enabled: z.boolean(), ssl_cert_path: z.string().nullable(),
  is_active: z.boolean(),
});
export type ProxyHost = z.infer<typeof proxyHostSchema>;
export const proxyHostPageSchema = z.object({ items: z.array(proxyHostSchema), page: z.number(), page_size: z.number(), total: z.number().int().nonnegative() });
export const nginxStatusSchema = z.object({ config_valid: z.boolean(), reload_requested: z.boolean() });
export const nginxCertificateSchema = z.object({ host_id: z.guid(), domain_name: z.string(), ssl_cert_path: z.string(), ssl_enabled: z.boolean() });

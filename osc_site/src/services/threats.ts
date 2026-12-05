import { threatsSchema, wafRulesSchema, type WafRule } from "@/validations/threats.schema";
import { tenantFetch } from "./tenant";

async function request(path: string, init: RequestInit) {
  // Kedua endpoint SE02 menggunakan konteks global superadmin.
  const response = await tenantFetch("/api/proxy/" + path, null, init);
  if (response.status === 401) throw new Error("Sesi telah berakhir. Silakan masuk kembali.");
  if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk tindakan ini.");
  if (!response.ok) throw new Error("Layanan belum tersedia.");
  return response;
}

export async function readThreats(signal: AbortSignal) {
  const response = await request("core/threats", { signal });
  return threatsSchema.parse(await response.json());
}

export async function readRules(signal: AbortSignal) {
  const response = await request("se/waf/rules", { signal });
  return wafRulesSchema.parse(await response.json());
}

export async function updateRule(rule: WafRule, signal: AbortSignal) {
  const query = new URLSearchParams({ id: rule.id, enabled: String(!rule.enabled) });
  await request("se/waf/rules?" + query, { method: "PUT", signal });
}

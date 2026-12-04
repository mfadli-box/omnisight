import { uptimeSchema } from "@/validations/uptime.schema";
import { tenantFetch } from "./tenant";

export async function readUptime(companyId: string, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/core/uptime", { company_id: companyId, area_id: null }, { signal });
  if (response.status === 401) throw new Error("Sesi telah berakhir. Silakan masuk kembali.");
  if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk melihat uptime perusahaan ini.");
  if (!response.ok) throw new Error("Layanan pemantauan uptime belum tersedia.");
  return uptimeSchema.parse(await response.json());
}

import { auditResponse } from "@/validations/audit.schema";

export async function loadAudit(signal: AbortSignal) {
  const response = await fetch("/api/proxy/cm/audit-trail", { cache: "no-store", signal });
  if (response.status === 401) throw new Error("Sesi berakhir. Silakan masuk kembali.");
  if (response.status === 403) throw new Error("Anda tidak memiliki akses ke audit trail.");
  if (!response.ok) throw new Error("Layanan audit belum tersedia.");
  return auditResponse.parse(await response.json()).data;
}

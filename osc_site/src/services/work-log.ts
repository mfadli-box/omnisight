import { tenantFetch } from "./tenant";
import type { Scope } from "@/validations/shell.schema";
import { queueResponse, reportResponse } from "@/validations/work-log.schema";

async function request(scope: Scope | null, suffix: string, options: RequestInit) {
  const response = await tenantFetch("/api/proxy/ag/work-log" + suffix, scope, options);
  if (response.status === 401) throw new Error("Sesi berakhir. Silakan masuk kembali.");
  if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk tindakan ini.");
  if (response.status === 409) throw new Error("Status antrean berubah. Perbarui daftar antrean.");
  if (!response.ok) throw new Error("Layanan laporan kerja belum tersedia.");
  return response;
}

export async function loadQueue(scope: Scope | null, page: number, signal: AbortSignal) {
  const response = await request(scope, "?page=" + page, { signal });
  return queueResponse.parse(await response.json());
}

export async function loadReport(scope: Scope | null, id: string, signal: AbortSignal) {
  const response = await request(scope, "/" + id, { signal });
  return reportResponse.parse(await response.json()).data.markdown;
}

export function forceSync(scope: Scope | null, id: string) {
  return request(scope, "/queue/" + id + "/force-sync", { method: "POST" });
}

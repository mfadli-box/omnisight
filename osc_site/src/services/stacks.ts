import { tenantFetch } from "./tenant";
import { dockerHosts, stackStatus, type StackAction, type StackDeployment } from "@/validations/stacks.schema";

export const offlineHostWarning = "Target host OFFLINE. Pilih host yang terhubung sebelum deploy.";

function check(response: Response) {
  if (response.ok) return;
  const messages: Record<number, string> = {
    400: "Konfigurasi Compose ditolak oleh engine.",
    401: "Sesi berakhir. Silakan masuk kembali.",
    403: "Anda tidak memiliki akses untuk operasi ini.",
    404: "Stack tidak ditemukan.",
    409: "Operasi lain sedang berjalan pada stack ini.",
    412: offlineHostWarning,
    413: "Dokumen Compose terlalu besar.",
  };
  throw new Error(messages[response.status] ?? "Engine tidak dapat dihubungi. Periksa kembali status stack.");
}

export async function readDockerHosts(company_id: string, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/ct/hosts", { company_id, area_id: null }, { signal });
  check(response);
  return dockerHosts.parse(await response.json());
}

export async function readStack(company_id: string | null, name: string, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/ct/stacks/" + name, company_id ? { company_id, area_id: null } : null, { signal });
  if (response.status === 404) return [];
  check(response);
  return stackStatus.parse(await response.json()).services;
}

export async function changeStack(company_id: string | null, name: string, action: StackAction, deployment?: StackDeployment) {
  const response = await tenantFetch("/api/proxy/ct/stacks/" + name + "/" + action, company_id ? { company_id, area_id: null } : null, {
    method: "POST", ...(deployment && { headers: { "Content-Type": "application/json" }, body: JSON.stringify(deployment) }),
  });
  check(response);
}

import { tenantFetch } from "./tenant";
import { stackStatus, type StackAction } from "@/validations/stacks.schema";

function check(response: Response) {
  if (response.ok) return;
  const messages: Record<number, string> = {
    400: "Konfigurasi Compose ditolak oleh engine.",
    401: "Sesi berakhir. Silakan masuk kembali.",
    403: "Anda tidak memiliki akses untuk operasi ini.",
    404: "Stack tidak ditemukan.",
    409: "Operasi lain sedang berjalan pada stack ini.",
    413: "Dokumen Compose terlalu besar.",
  };
  throw new Error(messages[response.status] ?? "Engine tidak dapat dihubungi. Periksa kembali status stack.");
}

export async function readStack(company_id: string | null, name: string, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/ct/stacks/" + name, company_id ? { company_id, area_id: null } : null, { signal });
  if (response.status === 404) return [];
  check(response);
  return stackStatus.parse(await response.json()).services;
}

export async function changeStack(company_id: string | null, name: string, action: StackAction, yaml: string) {
  const response = await tenantFetch("/api/proxy/ct/stacks/" + name + "/" + action, company_id ? { company_id, area_id: null } : null, {
    method: "POST", ...(action === "deploy" && { headers: { "Content-Type": "application/json" }, body: JSON.stringify({ compose_yaml: yaml }) }),
  });
  check(response);
}

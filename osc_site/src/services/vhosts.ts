import { tenantFetch } from "./tenant";
import { vhosts, type VhostInput } from "@/validations/vhost.schema";

async function request(company: string, suffix: string, init: RequestInit) {
  const response = await tenantFetch("/api/proxy/np/vhosts" + suffix, { company_id: company, area_id: null }, init);
  if (response.status === 401) throw new Error("Sesi berakhir. Silakan masuk kembali.");
  if (response.status === 403) throw new Error("Akses ke operasi ini ditolak.");
  if (response.status === 409) throw new Error("Konflik data. Muat ulang daftar virtual host.");
  if (!response.ok) throw new Error("Layanan virtual host gagal memproses permintaan.");
  return response;
}

export async function listHosts(company: string, signal: AbortSignal) {
  const response = await request(company, "", { signal });
  return vhosts.parse(await response.json());
}

export function saveHost(company: string, id: string | undefined, input: VhostInput) {
  return request(company, id ? "/" + id : "", { method: id ? "PATCH" : "POST",
    headers: { "Content-Type": "application/json" }, body: JSON.stringify(input) });
}

export function renewCertificate(company: string, id: string) {
  return request(company, "/" + id + "/renew", { method: "POST" });
}

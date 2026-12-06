import { subnetOptions, subnetSchema, allocationsSchema, observationsSchema } from "@/validations/ipam.schema";
import type { Scope } from "@/validations/shell.schema";
import { tenantFetch } from "./tenant";

async function request(scope: Scope, path: string, init: RequestInit) {
  const response = await tenantFetch("/api/proxy/np/ipam" + path, scope, init);
  if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk tindakan ini.");
  if (response.status === 409) throw new Error("Konflik alokasi. Alamat sudah diklaim pengguna lain.");
  if (!response.ok) throw new Error("Permintaan IPAM gagal. Silakan coba lagi.");
  return response.json();
}
export async function listSubnets(scope: Scope, signal: AbortSignal) {
  return subnetOptions.parse(await request(scope, "", { signal }));
}
export async function readSubnet(scope: Scope, id: string, signal: AbortSignal) {
  return subnetSchema.extend({ allocations: allocationsSchema, observations: observationsSchema }).parse(await request(scope, "/" + id, { signal }));
}
export async function changeAllocation(scope: Scope, id: string, ip: string, status: "ALLOCATED" | "RESERVED" | "FREE") {
  const release = status === "FREE";
  return request(scope, "/" + id + (release ? "/" + ip : ""), {
    method: release ? "PATCH" : "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify(release ? { status } : { ip_address: ip, status }),
  });
}

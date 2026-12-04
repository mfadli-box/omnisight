import { tenantFetch } from "./tenant";
import { inventorySchema, pruneResult } from "@/validations/container-images.schema";

function check(response: Response) {
  if (response.ok) return;
  if (response.status === 401) throw new Error("Sesi berakhir. Silakan masuk kembali.");
  if (response.status === 403) throw new Error("Akses CT02 ditolak.");
  if (response.status === 409) throw new Error("Host sedang menjalankan operasi lain.");
  throw new Error("Engine belum dapat mengonfirmasi permintaan.");
}

export async function readHosts(company_id: string, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/ct/images", { company_id, area_id: null }, { signal });
  check(response);
  return inventorySchema.parse(await response.json()).hosts;
}
export async function pruneImages(company_id: string, host_id: string) {
  const response = await tenantFetch("/api/proxy/ct/images/prune", { company_id, area_id: null }, {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ host_id }),
  });
  check(response);
  return pruneResult.parse(await response.json()).reclaimed_bytes;
}

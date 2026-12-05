import type { Scope } from "@/validations/shell.schema";
import { storeAssetsSchema } from "@/validations/store-assets.schema";
import { tenantFetch } from "./tenant";

export async function loadStoreAssets(scope: Scope, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/am/store-assets", scope, { signal });
  if (response.status === 401) throw new Error("Sesi berakhir. Silakan masuk kembali.");
  if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk melihat inventaris.");
  if (!response.ok) throw new Error("Inventaris toko gagal dimuat.");
  return storeAssetsSchema.parse(await response.json());
}

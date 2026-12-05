import { tenantFetch } from "./tenant";
import { inventorySchema, storesSchema, type Account } from "@/validations/hardware.schema";
import type { Scope } from "@/validations/shell.schema";

async function request(scope: Scope, path: string, init: RequestInit) {
  const response = await tenantFetch("/api/proxy/am/stores" + path, scope, init);
  if (response.status === 401) throw new Error("Sesi berakhir. Silakan masuk kembali.");
  if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk tindakan ini.");
  if (response.status === 409) throw new Error("Akun tersebut sudah terdaftar.");
  if (!response.ok) throw new Error("Permintaan gagal. Silakan coba lagi.");
  return response;
}

export async function listStores(scope: Scope, signal: AbortSignal) {
  return storesSchema.parse(await (await request(scope, "", { signal })).json());
}

export async function loadInventory(scope: Scope, store: string, signal: AbortSignal) {
  return inventorySchema.parse(await (await request(scope, "/" + store + "/hardware", { signal })).json());
}

export async function registerAccount(scope: Scope, store: string, account: Account) {
  await request(scope, "/" + store + "/accounts", { method: "POST",
    headers: { "Content-Type": "application/json" }, body: JSON.stringify(account) });
}

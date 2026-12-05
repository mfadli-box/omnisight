import { tenantFetch } from "./tenant";
import { rackList, rackMap, type Placement } from "@/validations/dcim.schema";

async function request(company: string, path: string, init: RequestInit) {
  const res = await tenantFetch("/api/proxy/am/racks" + path, { company_id: company, area_id: null }, init);
  if (res.status === 409) throw new Error("Posisi bertabrakan dengan perangkat lain.");
  if (res.status === 403) throw new Error("Anda tidak memiliki izin untuk tindakan ini.");
  if (!res.ok) throw new Error("Permintaan rak gagal. Silakan coba lagi.");
  return res;
}

export async function listRacks(company: string, signal: AbortSignal) {
  return rackList.parse(await (await request(company, "", { signal })).json())
    .map(r => ({ id: r.rack_id, label: r.rack_name }));
}

export async function loadRack(company: string, rack: string, signal: AbortSignal) {
  return rackMap.parse(await (await request(company, "/" + rack, { signal })).json());
}

export async function moveDevice(company: string, rack: string, p: Placement, start: number) {
  await request(company, "/" + rack + "/placements/" + p.asset_id, {
    method: "PUT", headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ start_u_position: start, u_height: p.u_height,
      weight_kg: p.weight_kg, power_draw_watts: p.power_draw_watts }),
  });
}

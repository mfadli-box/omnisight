import { agentMetricsSchema } from "@/validations/core.schema";
import { tenantFetch } from "./tenant";

export async function readAgentMetrics(companyId: string, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/core/agents", { company_id: companyId, area_id: null }, { signal });
  if (response.status === 401) throw new Error("Sesi telah berakhir.");
  if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk melihat metrik agen.");
  if (!response.ok) throw new Error("Metrik agen gagal dimuat.");
  return agentMetricsSchema.parse(await response.json());
}

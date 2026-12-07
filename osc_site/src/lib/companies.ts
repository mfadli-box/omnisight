import type { Company } from "@/types/company";
export type { Company } from "@/types/company";

export function companies(): Company[] {
  try {
    const value: unknown = JSON.parse(process.env.OMNISIGHT_COMPANIES || "[]");
    if (!Array.isArray(value)) return [];
    return value.filter((item): item is Company =>
      typeof item?.id === "string" && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(item.id) &&
      typeof item?.name === "string" && item.name.length > 0);
  } catch { return []; }
}

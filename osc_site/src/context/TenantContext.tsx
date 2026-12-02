"use client";

import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
import { areasSchema, companiesSchema, profileSchema, type Scope } from "@/validations/shell.schema";
import { ProfileUnavailable, shellRequest } from "@/services/tenant";

async function bootstrap(signal: AbortSignal) {
  const profile = profileSchema.parse(await shellRequest("me", null, { signal }));
  const scope = { company_id: profile.active_company_id, area_id: profile.active_area_id };
  const [companies, areas] = await Promise.all(["companies", "areas"].map(action => shellRequest(action, scope, { signal })));
  return { profile, scope, companies: companiesSchema.parse(companies), areas: areasSchema.parse(areas) };
}
type Data = Awaited<ReturnType<typeof bootstrap>>;
type Context = {
  data: Data | null; profileUnavailable: boolean; busy: boolean; error: string; reload: () => void;
  switchTenant: (scope: Scope) => Promise<void>;
};
const Tenant = createContext<Context | null>(null);
export function TenantProvider({ children }: { children: ReactNode }) {
  const [data, setData] = useState<Data | null>(null);
  const [profileUnavailable, setProfileUnavailable] = useState(false);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  const reload = useCallback(() => { setBusy(true); setData(null); setRevision(v => v + 1); }, []);
  useEffect(() => {
    const controller = new AbortController();
    setError("");
    setProfileUnavailable(false);
    bootstrap(controller.signal).then(next => {
      if (!controller.signal.aborted) setData(next);
    }).catch(cause => {
      if (controller.signal.aborted) return;
      setProfileUnavailable(cause instanceof ProfileUnavailable);
      setError("Konteks perusahaan gagal dimuat.");
    }).finally(() => { if (!controller.signal.aborted) setBusy(false); });
    return () => controller.abort();
  }, [revision]);
  async function switchTenant(next: Scope) {
    if (busy || !data) return;
    setBusy(true);
    try {
      await shellRequest("switch", data.scope, { method: "POST",
        headers: { "Content-Type": "application/json" }, body: JSON.stringify(next) });
      reload();
    } catch {
      // Baca ulang sesi karena perubahan mungkin sudah diterapkan sebelum koneksi terputus.
      reload();
      throw new Error("Peralihan konteks belum terkonfirmasi.");
    }
  }
  return <Tenant.Provider value={{ data, profileUnavailable, busy, error, reload, switchTenant }}>{children}</Tenant.Provider>;
}
export function useTenant() {
  const tenant = useContext(Tenant);
  if (!tenant) throw new Error("TenantProvider is required");
  return tenant;
}

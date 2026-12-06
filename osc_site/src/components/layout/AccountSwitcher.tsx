"use client";

import { useState } from "react";
import { useTenant } from "@/context/TenantContext";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";

export function AccountSwitcher({ portal }: { portal?: HTMLElement }) {
  const { data, busy, switchTenant } = useTenant();
  const [error, setError] = useState("");
  if (!data) return null;
  const companies = data.companies.map(c => ({ id: c.company_id, label: c.company_name }));
  const areas = data.areas.map(a => ({ id: a.area_id, label: a.area_name }));
  const company = companies.find(c => c.id === data.scope.company_id);
  function change(company_id: string, area_id: string | null) {
    setError("");
    void switchTenant({ company_id, area_id }).catch(() => setError("Periksa kembali perusahaan aktif."));
  }
  return <section className="space-y-3 border-b border-slate-200 p-4">
    <SearchableCombobox portal={portal} label="Perusahaan" disabled={busy} options={companies} value={company ?? null}
      onChange={c => { if (c && c.id !== company?.id) change(c.id, null); }} />
    {!!areas.length && <SearchableCombobox portal={portal} label="Area" options={areas} disabled={busy}
      value={areas.find(a => a.id === data.scope.area_id) ?? null}
      onChange={a => { if (a?.id !== data.scope.area_id) change(data.scope.company_id, a?.id ?? null); }} />}
    {error && <p role="alert">{error}</p>}
  </section>;
}

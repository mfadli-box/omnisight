"use client";

import { usePathname } from "next/navigation";
import { Fragment, type ReactNode } from "react";
import { useTenant } from "@/context/TenantContext";

export function DashboardContent({ children }: { children: ReactNode }) {
  const path = usePathname();
  const { data, profileUnavailable, busy, error, reload } = useTenant();
  if (busy) return <p className="p-4" role="status">Memuat konteks perusahaan…</p>;
  if (!data) return <><div className="p-4" role="alert">{error} <button onClick={reload} className="underline">Coba lagi</button></div>
    {profileUnavailable && ["/cm/audit-trail", "/ag/work-log", "/ct/stacks"].includes(path) && children}</>;
  return <Fragment key={data.scope.company_id + "/" + data.scope.area_id}>{children}</Fragment>;
}

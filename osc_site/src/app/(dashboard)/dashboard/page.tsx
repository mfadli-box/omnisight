"use client";

import Link from "next/link";
import { useTenant } from "@/context/TenantContext";

const modules = [
  ["CM03", "Audit Trail", "/cm/audit-trail"],
  ["MN01", "Metrik Agent", "/mn/agent-metrics"],
  ["SE01", "Vault PAM", "/se/pam-vault"],
  ["SE02", "Insiden Keamanan", "/se/threat-guard"],
] as const;

export default function DashboardPage() {
  const { data } = useTenant();
  const permissions = new Set(data?.profile.permissions.filter(item => item.can_read).map(item => item.sub_module_code));
  const visible = modules.filter(([code]) => permissions.has(code));
  return <main className="space-y-4 p-4 md:p-6">
    <h1 className="text-2xl font-semibold">Dashboard</h1>
    <p>{data?.companies.find(company => company.company_id === data.scope.company_id)?.company_name}</p>
    {visible.length ? <div className="grid gap-3 sm:grid-cols-2">
      {visible.map(([code, label, href]) => <Link className="panel font-medium hover:underline" key={code} href={href}>{label}</Link>)}
    </div> : <p className="panel">Belum ada modul yang diizinkan untuk akun ini.</p>}
  </main>;
}

"use client";

import { useTenant } from "@/context/TenantContext";

export default function SecurityPage() {
  const { data } = useTenant();
  return <main className="panel m-4 max-w-lg"><h1 className="section-title">Pengaturan keamanan</h1>
    <dl className="mt-4 flex justify-between"><dt>Autentikasi multifaktor</dt><dd>{data?.profile.is_mfa_active ? "Aktif" : "Nonaktif"}</dd></dl>
  </main>;
}

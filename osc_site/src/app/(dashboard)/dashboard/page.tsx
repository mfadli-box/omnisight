"use client";

import Link from "next/link";
import { ArrowUpRight, Building2, Layers3, MapPin, ShieldCheck } from "lucide-react";
import { useState } from "react";
import { useTenant } from "@/context/TenantContext";
import { groups } from "@/components/layout/navigation";

export default function DashboardPage() {
  const { data } = useTenant();
  const [search, setSearch] = useState("");
  if (!data) return null;
  const permissions = new Set(data.profile.permissions.filter(item => item.can_read).map(item => item.sub_module_code));
  const modules = groups.flatMap(([group, prefix, entries]) =>
    entries.filter(([code]) => permissions.has(code)).map(([code, label, slug]) =>
      ({ code, label, group, href: "/" + prefix + "/" + slug })));
  const query = search.trim().toLowerCase();
  const visible = modules.filter(module => [module.code, module.label, module.group]
    .some(value => value.toLowerCase().includes(query)));
  const company = data.companies.find(item => item.company_id === data.scope.company_id);
  const area = data.areas.find(item => item.area_id === data.scope.area_id);
  const stats = [
    { label: "Perusahaan aktif", value: company?.company_name ?? "—", icon: Building2 },
    { label: "Area aktif", value: area?.area_name ?? "Semua area yang diizinkan", icon: MapPin },
    { label: "Modul tersedia", value: new Set(modules.map(module => module.code)).size, icon: Layers3 },
    { label: "Peran akun", value: data.profile.role_name, icon: ShieldCheck },
  ];

  return <main className="mx-auto max-w-screen-2xl space-y-5 px-4 py-6 sm:px-6 lg:space-y-7 lg:px-8 lg:py-8">
    <header>
      <h1 className="text-2xl font-semibold tracking-tight sm:text-3xl">Dashboard</h1>
      <p className="mt-1 text-sm text-slate-600">Ringkasan akses dan modul operasional OmniSight.</p>
    </header>
    <dl className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
      {stats.map(({ label, value, icon: Icon }) => <div key={label} className="panel min-w-0 !p-4 shadow-sm">
        <dt className="flex items-center justify-between gap-2 text-sm font-medium text-slate-600">
          {label}<Icon size={17} className="shrink-0 text-teal-800" aria-hidden="true" />
        </dt>
        <dd className="mt-3 break-words text-lg font-semibold tracking-tight">{value}</dd>
      </div>)}
    </dl>
    <section aria-labelledby="modules-title" className="panel shadow-sm">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <h2 className="section-title" id="modules-title">Modul operasional</h2>
        {modules.length > 0 && <input type="search" aria-label="Cari modul" placeholder="Cari modul…"
          value={search} onChange={event => setSearch(event.target.value)} className="field sm:max-w-64" />}
      </div>
      {visible.length ? <ul className="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
        {visible.map(({ label, href, group }) => <li key={href}>
          <Link href={href} className="flex min-h-16 items-center justify-between gap-3 rounded-lg border border-slate-200 px-3 py-2 hover:border-teal-700 hover:bg-teal-50/60">
            <span className="min-w-0"><span className="block break-words text-sm font-medium">{label}</span>
              <span className="block text-xs text-slate-600">{group}</span></span>
            <ArrowUpRight size={17} className="shrink-0 text-teal-800" aria-hidden="true" />
          </Link>
        </li>)}
      </ul> : <p className="text-sm text-slate-600" role="status">{modules.length ? "Tidak ada modul yang cocok." : "Belum ada modul yang diizinkan untuk akun ini."}</p>}
    </section>
  </main>;
}

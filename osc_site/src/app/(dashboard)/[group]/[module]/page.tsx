"use client";

import { notFound } from "next/navigation";
import { groups } from "@/components/layout/navigation";
import { useTenant } from "@/context/TenantContext";

export default function ModulePage({ params }: { params: { group: string; module: string } }) {
  const { data } = useTenant();
  const module = groups.find(([, prefix]) => prefix === params.group)?.[2].find(([, , slug]) => slug === params.module);
  if (!module || !data?.profile.permissions.some(p => p.sub_module_code === module[0] && p.can_read)) notFound();
  return <main className="p-6"><h1 className="section-title">{module[1]}</h1><p>Halaman modul ini belum tersedia.</p></main>;
}

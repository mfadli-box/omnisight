"use client";

import { usePathname } from "next/navigation";
import { groups } from "./navigation";

export function Breadcrumbs() {
  const segments = usePathname().split("/").filter(Boolean);
  const group = groups.find(([, prefix]) => prefix === segments[0]);
  const entry = group?.[2].find(([, , slug]) => slug === segments[1]);
  const labels = ["Beranda", ...segments.map((segment, i) => {
    if (!i && group) return group[0];
    if (i === 1 && entry) return entry[1];
    return /^[a-f\d-]{36}$/i.test(segment) ? "Rincian" : segment.replace(/-/g, " ");
  })];
  return <nav aria-label="Jejak halaman"><ol className="flex flex-wrap items-center gap-x-2 text-xs text-slate-600">
    {labels.map((label, i) => <li key={i} aria-current={i === labels.length - 1 ? "page" : undefined}>
      {i > 0 && <span aria-hidden className="mr-2">/</span>}{label}</li>)}
  </ol></nav>;
}

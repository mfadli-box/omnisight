"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useTenant } from "@/context/TenantContext";
import { AccountSwitcher } from "./AccountSwitcher";
import { groups } from "./navigation";
import { useSidebar } from "./SidebarProvider";

export function AppSidebar() {
  const { collapsed, mobileOpen, close } = useSidebar();
  const { data } = useTenant();
  const path = usePathname();
  const readable = new Set(data?.profile.permissions.filter(p => p.can_read).map(p => p.sub_module_code));
  return <aside id="dashboard-sidebar" aria-label="Menu dashboard"
    className={`shrink-0 overflow-hidden border-r bg-white transition-[width] duration-200 motion-reduce:transition-none
      ${mobileOpen ? "block w-full" : "hidden"} md:block ${collapsed ? "md:invisible md:w-0" : "md:w-72"}`}>
    <div className="max-h-[75dvh] overflow-y-auto md:sticky md:top-0 md:max-h-screen md:w-72">
      <div className="border-b px-4 py-5 text-xl font-semibold text-teal-900">OmniSight</div>
      <AccountSwitcher />
      <nav aria-label="Modul" className="space-y-4 p-4">
        {groups.map(([group, prefix, entries]) => {
          const visible = entries.filter(([code]) => readable.has(code));
          return visible.length > 0 && <section key={prefix}><h2 className="mb-1 text-xs font-semibold text-slate-500">{group}</h2>
            {visible.map(([code, label, slug]) => {
              const href = "/" + prefix + "/" + slug;
              return <Link key={code} href={href} onClick={close} aria-current={path === href ? "page" : undefined}
                className="block rounded px-2 py-1.5 text-sm hover:bg-slate-100 aria-[current=page]:bg-teal-50 aria-[current=page]:text-teal-900">{label}</Link>;
            })}</section>;
        })}
        {data && !readable.size && <p className="text-sm">Belum ada akses modul.</p>}
      </nav>
    </div>
  </aside>;
}

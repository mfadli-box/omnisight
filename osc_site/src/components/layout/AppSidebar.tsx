"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useId, useRef, useState } from "react";
import { LayoutDashboard, Radar, X } from "lucide-react";
import { useTenant } from "@/context/TenantContext";
import { AccountSwitcher } from "./AccountSwitcher";
import { groups } from "./navigation";
import { useSidebar } from "./SidebarProvider";

const navLink = "flex min-h-10 items-center gap-2 rounded-lg px-3 text-sm font-medium hover:bg-slate-100 aria-[current=page]:bg-teal-50 aria-[current=page]:text-teal-900";

function SidebarContents({ portal, onClose }: { portal?: HTMLElement; onClose?: () => void }) {
  const { data } = useTenant();
  const path = usePathname();
  const readable = new Set(data?.profile.permissions.filter(p => p.can_read).map(p => p.sub_module_code));
  return <>
    <div className="flex h-16 items-center gap-3 border-b border-slate-200 px-4">
      <Link href="/dashboard" onClick={onClose} className="flex items-center gap-3 font-semibold tracking-tight">
        <span className="grid size-9 place-items-center rounded-xl bg-teal-900 text-white"><Radar size={20} /></span>
        OmniSight
      </Link>
      {onClose && <button autoFocus type="button" onClick={onClose} aria-label="Tutup menu"
        className="ml-auto grid size-11 place-items-center rounded-lg hover:bg-slate-100"><X size={20} /></button>}
    </div>
    <div className="min-h-0 flex-1 overflow-y-auto">
      <AccountSwitcher portal={portal} />
      <nav aria-label="Modul" className="space-y-4 px-3 py-4">
        <Link href="/dashboard" onClick={onClose} aria-current={path === "/dashboard" ? "page" : undefined}
          className={navLink}><LayoutDashboard size={17} /> Ringkasan</Link>
        {groups.map(([group, prefix, entries]) => {
          const visible = entries.filter(([code]) => readable.has(code));
          return visible.length > 0 && <section key={prefix}>
            <h2 className="px-3 pb-1.5 text-xs font-semibold text-slate-500">{group}</h2>
            {visible.map(([, label, slug]) => {
              const href = "/" + prefix + "/" + slug;
              return <Link key={href} href={href} onClick={onClose} aria-current={path === href ? "page" : undefined}
                className={navLink}>{label}</Link>;
            })}
          </section>;
        })}
        {data && !readable.size && <p className="px-3 text-sm text-slate-600">Belum ada akses modul.</p>}
      </nav>
    </div>
  </>;
}

export function AppSidebar() {
  const { collapsed, mobileOpen, close } = useSidebar();
  const dialog = useRef<HTMLDialogElement>(null);
  const [portal, setPortal] = useState<HTMLDivElement | null>(null);
  const label = useId();
  useEffect(() => {
    const panel = dialog.current;
    if (mobileOpen && panel && !panel.open) panel.showModal();
    if (!mobileOpen && panel?.open) panel.close();
  }, [mobileOpen]);
  useEffect(() => {
    const desktop = window.matchMedia("(min-width: 768px)");
    function dismiss() {
      if (desktop.matches) close();
    }
    desktop.addEventListener("change", dismiss);
    return () => desktop.removeEventListener("change", dismiss);
  }, [close]);

  return <>
    <aside id="dashboard-sidebar" aria-label="Menu dashboard"
      className={`sticky top-0 hidden h-dvh shrink-0 overflow-hidden border-slate-200 bg-white transition-[width] duration-200 motion-reduce:transition-none md:block ${collapsed ? "invisible w-0" : "w-60 border-r lg:w-64"}`}>
      <div className="flex h-full w-60 flex-col lg:w-64"><SidebarContents /></div>
    </aside>
    <dialog id="dashboard-mobile-sidebar" ref={dialog} aria-labelledby={label} onClose={close}
      className="fixed inset-y-0 left-0 right-auto m-0 h-dvh max-h-none w-[min(20rem,calc(100%-2rem))] max-w-none bg-white p-0 text-slate-900 shadow-xl backdrop:bg-slate-950/45 md:hidden"
      onClick={event => { if (event.target === event.currentTarget) close(); }}>
      <h2 id={label} className="sr-only">Menu dashboard</h2>
      {mobileOpen && <div ref={setPortal} className="flex h-full flex-col">
        <SidebarContents portal={portal ?? undefined} onClose={close} />
      </div>}
    </dialog>
  </>;
}

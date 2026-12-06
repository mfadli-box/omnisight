"use client";

import { useEffect, useState } from "react";
import { PanelLeft } from "lucide-react";
import { Breadcrumbs } from "./Breadcrumbs";
import { useSidebar } from "./SidebarProvider";
import { UserProfileDropdown } from "./UserProfileDropdown";
import { useTenant } from "@/context/TenantContext";

export function HeaderNav() {
  const { collapsed, mobileOpen, toggle } = useSidebar();
  const { data } = useTenant();
  const [online, setOnline] = useState(false);
  useEffect(() => {
    if (!data) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    let socket: WebSocket;
    function connect() {
      const url = new URL("/api/v1/agents/status", window.location.href);
      url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
      socket = new WebSocket(url);
      socket.onopen = () => { if (!disposed) setOnline(true); };
      socket.onclose = () => {
        if (!disposed) { setOnline(false); timer = setTimeout(connect, 15000); }
      };
    }
    connect();
    return () => { disposed = true; clearTimeout(timer); socket.close(); setOnline(false); };
  }, [data]);
  return <header className="flex min-h-16 items-center gap-2 border-b border-slate-200 bg-white px-3 sm:gap-3 sm:px-5">
    <button onClick={toggle} aria-label="Buka atau tutup menu" aria-controls="dashboard-mobile-sidebar"
      aria-expanded={mobileOpen} className="grid size-11 shrink-0 place-items-center rounded-lg hover:bg-slate-100 md:hidden"><PanelLeft size={18} /></button>
    <button onClick={toggle} aria-label="Buka atau tutup menu" aria-controls="dashboard-sidebar"
      aria-expanded={!collapsed} className="hidden size-10 shrink-0 place-items-center rounded-lg hover:bg-slate-100 md:grid"><PanelLeft size={18} /></button>
    <Breadcrumbs />
    <span role="status" aria-label={online ? "Kanal status agen terhubung" : "Kanal status agen terputus"} className="ml-auto shrink-0 rounded-full border border-slate-200 px-2 py-1 text-xs text-slate-700"><span aria-hidden className={online ? "text-green-700" : "text-slate-400"}>● </span>
      <span className="hidden lg:inline">Status </span>Agen</span><UserProfileDropdown />
  </header>;
}

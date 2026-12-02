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
  return <header className="flex min-h-16 flex-wrap items-center gap-3 border-b bg-white px-4">
    <button onClick={toggle} aria-label="Buka atau tutup menu" aria-controls="dashboard-sidebar"
      aria-expanded={mobileOpen} className="rounded p-2 hover:bg-slate-100 md:hidden"><PanelLeft size={18} /></button>
    <button onClick={toggle} aria-label="Buka atau tutup menu" aria-controls="dashboard-sidebar"
      aria-expanded={!collapsed} className="hidden rounded p-2 hover:bg-slate-100 md:block"><PanelLeft size={18} /></button>
    <Breadcrumbs />
    <span role="status" className="ml-auto text-xs text-slate-600"><span className={online ? "text-green-700" : "text-slate-400"}>● </span>
      Agen {online ? "terhubung" : "terputus"}</span><UserProfileDropdown />
  </header>;
}

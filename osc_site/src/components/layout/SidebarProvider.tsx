"use client";

import { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from "react";
const Sidebar = createContext({ collapsed: false, mobileOpen: false, toggle: () => {}, close: () => {} });
export const useSidebar = () => useContext(Sidebar);
export function SidebarProvider({ children }: { children: ReactNode }) {
  const [collapsed, setCollapsed] = useState(false);
  const [mobileOpen, setMobileOpen] = useState(false);
  useEffect(() => {
    try { setCollapsed(localStorage.getItem("sidebar.collapsed") === "true"); } catch {}
  }, []);
  const close = useCallback(() => setMobileOpen(false), []);
  function toggle() {
    if (window.matchMedia("(min-width: 768px)").matches) {
      setCollapsed(!collapsed);
      try { localStorage.setItem("sidebar.collapsed", String(!collapsed)); } catch {}
    } else setMobileOpen(!mobileOpen);
  }
  return <Sidebar.Provider value={{ collapsed, mobileOpen, toggle, close }}>{children}</Sidebar.Provider>;
}

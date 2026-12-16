"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { ChevronLeft, ChevronRight, LayoutDashboard } from "lucide-react";
import { navigation } from "./navigation";

type Props = { sections: string[]; collapsed?: boolean; onToggle?: () => void; onNavigate?: () => void };

export function AppSidebar({ sections, collapsed = false, onToggle, onNavigate }: Props) {
  const pathname = usePathname();
  return <aside className={collapsed ? "sidebar sidebar-collapsed" : "sidebar"}>
    <div className="sidebar-brand-row">
      <Link href="/dashboard" className="side-brand" onClick={onNavigate} aria-label="Dasbor OmniSight">
        <span aria-hidden="true">◈</span>{!collapsed && "OmniSight"}
      </Link>
      {onToggle && <button className="sidebar-toggle" onClick={onToggle}
        aria-label={collapsed ? "Perluas sidebar" : "Ciutkan sidebar"} aria-expanded={!collapsed}>
        {collapsed ? <ChevronRight size={17} /> : <ChevronLeft size={17} />}
      </button>}
    </div>
    <nav aria-label="Navigasi utama" className="sidebar-nav">
      <Link href="/dashboard" onClick={onNavigate} aria-label="Ringkasan"
        className={pathname === "/dashboard" ? "sidebar-link active" : "sidebar-link"}
        aria-current={pathname === "/dashboard" ? "page" : undefined}>
        <LayoutDashboard size={18} />{!collapsed && <span>Ringkasan</span>}
      </Link>
      {navigation.map(({ label, items }) => {
        const visible = items.filter((item) => item.codes.some((code) => sections.includes(code)));
        if (!visible.length) return null;
        return <div key={label} className="sidebar-group">
          {!collapsed && <div className="side-caption">{label}</div>}
          {visible.map(({ name, icon: Icon, href }) => {
            const active = pathname === href || pathname.startsWith(href + "/");
            return <Link key={href} href={href} onClick={onNavigate} aria-label={name}
              aria-current={active ? "page" : undefined} className={active ? "sidebar-link active" : "sidebar-link"}>
              <Icon size={18} />{!collapsed && <span>{name}</span>}
            </Link>;
          })}
        </div>;
      })}
    </nav>
  </aside>;
}

"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { LayoutDashboard } from "lucide-react";
import { Brand } from "./Brand";
import { visibleNavigation } from "./navigation";

type Props = { sections: string[]; collapsed?: boolean; onNavigate?: () => void };

export function AppSidebar({ sections, collapsed = false, onNavigate }: Props) {
  const pathname = usePathname();
  return <aside className={collapsed ? "sidebar sidebar-collapsed" : "sidebar"} data-slot="sidebar">
    <div className="sidebar-brand-row" data-slot="sidebar-header">
      <Link href="/dashboard" className="side-brand" onClick={onNavigate} aria-label="Dasbor North Axis">
        <Brand iconOnly={collapsed} />
      </Link>
    </div>
    <nav aria-label="Navigasi utama" className="sidebar-nav" data-slot="sidebar-content">
      {!collapsed && <div className="side-caption">Presentasi</div>}
      <Link href="/dashboard" onClick={onNavigate} aria-label="Ringkasan"
        title={collapsed ? "Ringkasan" : undefined}
        className={pathname === "/dashboard" ? "sidebar-link active" : "sidebar-link"}
        aria-current={pathname === "/dashboard" ? "page" : undefined}>
        <LayoutDashboard size={16} aria-hidden="true" />{!collapsed && <span>Ringkasan</span>}
      </Link>
      {visibleNavigation(sections).map(({ label, items }) => (
        <div key={label} className="sidebar-group">
          {!collapsed && <div className="side-caption">{label}</div>}
          {items.map(({ name, icon: Icon, href }) => {
            const active = pathname === href || pathname.startsWith(href + "/");
            return <Link key={href} href={href} onClick={onNavigate} aria-label={name}
              title={collapsed ? name : undefined}
              aria-current={active ? "page" : undefined} className={active ? "sidebar-link active" : "sidebar-link"}>
              <Icon size={16} aria-hidden="true" />{!collapsed && <span>{name}</span>}
            </Link>;
          })}
        </div>
      ))}
    </nav>
  </aside>;
}

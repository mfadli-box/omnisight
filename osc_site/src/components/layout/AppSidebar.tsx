"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { Activity, Boxes, Building2, ClipboardCheck, ChevronLeft, ChevronRight, Database, KeyRound, LayoutDashboard, LockKeyhole, MapPin, Network, Shield, Ticket, Users, Waypoints } from "lucide-react";

const modules = [
  { name: "Perusahaan", icon: Building2, href: "/settings/companies" },
  { name: "Area", icon: MapPin, href: "/settings/areas" },
  { name: "User & RBAC", icon: Users, href: "/settings/users" },
  { name: "Peran & Izin", icon: ClipboardCheck, href: "/settings/roles" },
  { name: "Audit Trail", icon: ClipboardCheck, href: "/settings/audit-trail" },
  { name: "Gateway", icon: Waypoints, href: "/gateway/mcp" },
  { name: "Nginx Reverse Proxy", icon: Network, href: "/gateway/nginx" },
  { name: "Container", icon: Boxes },
  { name: "Monitoring", icon: Activity, href: "/telemetry" },
  { name: "Network", icon: Network },
  { name: "CMDB", icon: Database, href: "/cmdb/stores" },
  { name: "Ticketing", icon: Ticket },
  { name: "Security", icon: Shield },
  { name: "PM", icon: KeyRound },
];

type Props = { collapsed?: boolean; onToggle?: () => void; onNavigate?: () => void };

export function AppSidebar({ collapsed = false, onToggle, onNavigate }: Props) {
  const pathname = usePathname();
  return <aside className={`sidebar ${collapsed ? "sidebar-collapsed" : ""}`}>
    <div className="sidebar-brand-row"><Link href="/dashboard" className="side-brand" onClick={onNavigate} aria-label="OmniSight dashboard"><span>◈</span>{!collapsed && "OmniSight"}</Link>
      {onToggle && <button className="sidebar-toggle" onClick={onToggle} aria-label={collapsed ? "Perluas sidebar" : "Ciutkan sidebar"} aria-expanded={!collapsed}>{collapsed ? <ChevronRight size={17} /> : <ChevronLeft size={17} />}</button>}
    </div>
    <nav aria-label="Navigasi utama" className="sidebar-nav">
      <Link href="/dashboard" onClick={onNavigate} className={`sidebar-link ${pathname === "/dashboard" ? "active" : ""}`} title={collapsed ? "Overview" : undefined} aria-current={pathname === "/dashboard" ? "page" : undefined}><LayoutDashboard size={18} />{!collapsed && <span>Overview</span>}</Link>
      {!collapsed && <div className="side-caption">MODUL</div>}
      {modules.map(({ name, icon: Icon, href }) => href ? (
        <Link key={name} href={href} onClick={onNavigate} className={`sidebar-link ${pathname === href || pathname.startsWith(`${href}/`) ? "active" : ""}`} title={collapsed ? name : undefined} aria-label={collapsed ? name : undefined} aria-current={pathname === href ? "page" : undefined}>
          <Icon size={18} />{!collapsed && <span>{name}</span>}
        </Link>
      ) : <div key={name} className="sidebar-link sidebar-unavailable" aria-disabled="true" title={`${name} belum tersedia`}><Icon size={18} />{!collapsed && <span>{name}</span>}</div>)}
    </nav>
    {!collapsed && <div className="side-bottom"><LockKeyhole size={16} /><span>OmniSight<small>Operations workspace</small></span></div>}
  </aside>;
}

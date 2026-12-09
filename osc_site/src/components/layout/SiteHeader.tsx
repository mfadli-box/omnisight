"use client";
import { useState } from "react";
import { usePathname, useRouter } from "next/navigation";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Bell, ChevronDown, LogOut, UserRound } from "lucide-react";
import { useCompanyStore } from "@/store/useCompanyStore";
import { CompanySwitcher } from "./CompanySwitcher";
import { MobileNav } from "./MobileNav";
import { ThemeToggle } from "./ThemeToggle";

export function SiteHeader() {
  const router = useRouter();
  const pathname = usePathname();
  const clearCompany = useCompanyStore((state) => state.setCompany);
  const [error, setError] = useState("");
  async function logout() {
    setError("");
    try {
      const response = await fetch("/api/proxy/auth/logout", { method: "POST", headers: { "Content-Type": "application/json" }, body: "{}" });
      if (!response.ok) throw new Error("logout failed");
      clearCompany(null);
      router.push("/login");
      router.refresh();
    } catch { setError("Gagal keluar. Silakan coba lagi."); }
  }
  return <header className="header">
    <div className="header-leading"><MobileNav /><div className="breadcrumb">Workspace <span>/</span> <strong>{pathname === "/gateway/nginx" ? "Nginx Reverse Proxy" : pathname.startsWith("/cmdb/") ? "Aset toko" : pathname === "/settings/companies" ? "Perusahaan" : pathname === "/settings/audit-trail" ? "Audit Trail" : pathname === "/settings/areas" ? "Area" : pathname === "/settings/roles" ? "Peran & izin" : pathname === "/settings/users" ? "Pengguna" : pathname === "/telemetry" ? "Monitoring" : "Overview"}</strong></div></div>
    <div className="header-actions"><CompanySwitcher /><ThemeToggle />
      <Dropdown.Root><Dropdown.Trigger asChild><button className="icon-button" aria-label="Notifikasi"><Bell size={19} /></button></Dropdown.Trigger><Dropdown.Portal><Dropdown.Content className="header-menu" align="end" sideOffset={8}><div className="menu-empty">Notifikasi belum tersedia.</div></Dropdown.Content></Dropdown.Portal></Dropdown.Root>
      <Dropdown.Root><Dropdown.Trigger asChild><button className="profile-trigger" aria-label="Menu pengguna"><UserRound size={18} /><ChevronDown size={14} /></button></Dropdown.Trigger><Dropdown.Portal><Dropdown.Content className="header-menu" align="end" sideOffset={8}><Dropdown.Item className="header-menu-item" onSelect={logout}><LogOut size={16} />Keluar</Dropdown.Item></Dropdown.Content></Dropdown.Portal></Dropdown.Root>
    </div>{error && <div className="header-error" role="alert">{error}</div>}
  </header>;
}

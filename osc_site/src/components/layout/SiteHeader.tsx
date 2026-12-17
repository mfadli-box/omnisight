"use client";
import { Button } from "@/components/ui/button";
import { useState } from "react";
import { useRouter } from "next/navigation";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { LogOut, PanelLeft, UserRound } from "lucide-react";
import { useCompanyStore } from "@/store/useCompanyStore";
import { CompanySwitcher } from "./CompanySwitcher";
import { MobileNav } from "./MobileNav";
import { ThemeToggle } from "./ThemeToggle";
import { SearchDialog } from "./SearchDialog";

export function SiteHeader({ sections, collapsed, onToggle }: { sections: string[]; collapsed: boolean; onToggle: () => void }) {
  const router = useRouter();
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
    } catch { setError("Gagal Keluar. Silakan Coba Lagi."); }
  }
  return <header className="header">
    <div className="header-leading">
      <Button variant="ghost" className="icon-button studio-icon-button studio-sidebar-trigger" type="button" onClick={onToggle}
        aria-label={collapsed ? "Perluas sidebar" : "Ciutkan sidebar"} aria-expanded={!collapsed} aria-controls="workspace-sidebar">
        <PanelLeft size={17} aria-hidden="true" />
      </Button>
      <MobileNav sections={sections} />
      <span className="studio-header-divider" aria-hidden="true" />
      <SearchDialog sections={sections} />
    </div>
    <div className="header-actions"><CompanySwitcher /><ThemeToggle />
      <Dropdown.Root><Dropdown.Trigger asChild><Button variant="ghost" className="profile-trigger" aria-label="Menu pengguna"><UserRound size={16} aria-hidden="true" /></Button></Dropdown.Trigger><Dropdown.Portal><Dropdown.Content className="header-menu" align="end" sideOffset={8}><Dropdown.Item className="header-menu-item" onSelect={logout}><LogOut size={16} aria-hidden="true" />Keluar</Dropdown.Item></Dropdown.Content></Dropdown.Portal></Dropdown.Root>
    </div>{error && <div className="header-error" role="alert">{error}</div>}
  </header>;
}

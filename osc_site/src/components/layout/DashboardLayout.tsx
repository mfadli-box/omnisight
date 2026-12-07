"use client";
import { useEffect, useState } from "react";
import type { Company } from "@/types/company";
import { useCompanyStore } from "@/store/useCompanyStore";
import { AppSidebar } from "./AppSidebar";
import { SiteHeader } from "./SiteHeader";

export function DashboardLayout({ children, companies, initialCompany }: { children: React.ReactNode; companies: Company[]; initialCompany: string }) {
  const [collapsed, setCollapsed] = useState(false);
  const setCompany = useCompanyStore((state) => state.setCompany);
  const setCompanies = useCompanyStore((state) => state.setCompanies);
  useEffect(() => { setCompany(initialCompany); setCompanies(companies); }, [initialCompany, companies, setCompany, setCompanies]);
  return <div className="shell"><div className="desktop-sidebar"><AppSidebar collapsed={collapsed} onToggle={() => setCollapsed((value) => !value)} /></div><div className="workspace"><SiteHeader /><main className="content">{children}</main></div></div>;
}

"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState } from "react";
import type { Company } from "@/types/company";
import { useCompanyStore } from "@/store/useCompanyStore";
import { AppSidebar } from "./AppSidebar";
import { SiteHeader } from "./SiteHeader";
import { pageFor } from "./navigation";
import { WorkspaceCompany } from "./workspace-company";

type Workspace = { companies: Company[]; sections: string[] };

export function DashboardLayout({ children, initialCompany }: { children: React.ReactNode; initialCompany: string }) {
  const [collapsed, setCollapsed] = useState(false);
  const [workspace, setWorkspace] = useState<Workspace>();
  const [failure, setFailure] = useState<number>();
  const setCompany = useCompanyStore((state) => state.setCompany);
  const setCompanies = useCompanyStore((state) => state.setCompanies);
  const page = pageFor(usePathname());
  useEffect(() => {
    const abort = new AbortController();
    fetch("/api/proxy/protected/workspace", { signal: abort.signal, cache: "no-store" })
      .then(async (response) => {
        if (!response.ok) { setFailure(response.status); return; }
        const data: Workspace = await response.json();
        if (abort.signal.aborted) return;
        setCompany(initialCompany);
        setCompanies(data.companies);
        setWorkspace(data);
      })
      .catch(() => { if (!abort.signal.aborted) setFailure(503); });
    return () => abort.abort();
  }, [initialCompany, setCompany, setCompanies]);

  if (failure) return <main className="content">
    <h1>{failure === 401 || failure === 403 ? "Sesi Berakhir" : "Ruang Kerja Belum Tersedia"}</h1>
    <Link href="/login">Kembali ke Halaman Masuk</Link>
  </main>;
  if (!workspace) return <main className="content" role="status">Memuat Ruang Kerja…</main>;
  const company = workspace.companies.find((item) => item.id === initialCompany);
  if (!company) return <main className="content">
    <h1>Perusahaan tidak tersedia</h1>
    <Link href="/login">Kembali ke Halaman Masuk</Link>
  </main>;
  const allowed = !page || page.codes.some((code) => workspace.sections.includes(code));

  return <div className="shell" data-slot="sidebar-wrapper" data-sidebar-state={collapsed ? "collapsed" : "expanded"}>
    <div className="desktop-sidebar" id="workspace-sidebar">
      <AppSidebar sections={workspace.sections} collapsed={collapsed} />
    </div>
    <div className="workspace" data-slot="sidebar-inset">
      <SiteHeader sections={workspace.sections} collapsed={collapsed} onToggle={() => setCollapsed((value) => !value)} />
      <main className="content">{allowed ? <WorkspaceCompany.Provider value={company}>{children}</WorkspaceCompany.Provider> : <div role="alert">
        <h1>Akses Dibatasi</h1><p>Peran Anda di perusahaan ini tidak memiliki izin untuk membuka halaman tersebut.</p>
      </div>}</main>
    </div>
  </div>;
}

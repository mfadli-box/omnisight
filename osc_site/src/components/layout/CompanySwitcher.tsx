"use client";

import { useState } from "react";
import { usePathname, useRouter } from "next/navigation";
import * as Popover from "@radix-ui/react-popover";
import { Command } from "cmdk";
import { Building2, Check, ChevronsUpDown } from "lucide-react";
import { useCompanyStore } from "@/store/useCompanyStore";

export function CompanySwitcher() {
  const [open, setOpen] = useState(false);
  const router = useRouter();
  const pathname = usePathname();
  const companies = useCompanyStore((state) => state.companies);
  const current = useCompanyStore((state) => state.currentCompanyId);
  const setCompanyId = useCompanyStore((state) => state.setCompanyId);
  const selected = companies.find((company) => company.id === current);

  return <Popover.Root open={open} onOpenChange={setOpen}>
    <Popover.Trigger asChild>
      <button className="company-trigger" aria-label="Pilih perusahaan" aria-expanded={open}>
        <Building2 size={17} aria-hidden="true" /><span>{selected?.name ?? "Pilih perusahaan"}</span><ChevronsUpDown size={15} aria-hidden="true" />
      </button>
    </Popover.Trigger>
    <Popover.Portal><Popover.Content className="company-popover" align="end" sideOffset={8}>
      <Command label="Cari perusahaan">
        <Command.Input className="company-search" placeholder="Cari perusahaan..." />
        <Command.List className="company-list"><Command.Empty className="company-empty">Perusahaan tidak ditemukan.</Command.Empty>
          {companies.map((company) => <Command.Item key={company.id} value={`${company.name} ${company.id}`} className="company-option" onSelect={() => {
            setOpen(false);
            if (company.id !== current) {
              setCompanyId(company.id);
              const search = new URLSearchParams({ company: company.id });
              if (pathname === "/cmdb/stores" || pathname.startsWith("/cmdb/stores/")) search.set("next", "/cmdb/stores");
              else if (pathname === "/gateway/nginx" || pathname === "/gateway/mcp" || pathname === "/telemetry" || pathname === "/settings/users" || pathname === "/settings/roles" || pathname === "/settings/companies" || pathname === "/settings/areas" || pathname === "/settings/audit-trail") search.set("next", pathname);
              router.push(`/login?${search}`);
            }
          }}><span>{company.name}</span>{company.id === current && <Check size={16} aria-label="Dipilih" />}</Command.Item>)}
        </Command.List>
      </Command>
    </Popover.Content></Popover.Portal>
  </Popover.Root>;
}

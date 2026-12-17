"use client";

import { Button } from "@/components/ui/button";
import { useState } from "react";
import { usePathname, useRouter } from "next/navigation";
import * as Popover from "@radix-ui/react-popover";
import { Command } from "cmdk";
import { Building2, Check, ChevronsUpDown } from "lucide-react";
import { pageFor } from "./navigation";
import { useCompanyStore } from "@/store/useCompanyStore";

export function CompanySwitcher() {
  const [open, setOpen] = useState(false);
  const router = useRouter();
  const pathname = usePathname();
  const companies = useCompanyStore((state) => state.companies);
  const current = useCompanyStore((state) => state.currentCompanyId);
  const selected = companies.find((company) => company.id === current);

  return <Popover.Root open={open} onOpenChange={setOpen}>
    <Popover.Trigger asChild>
      <Button variant="ghost" className="company-trigger" aria-label="Pilih perusahaan" aria-expanded={open}>
        <Building2 size={17} aria-hidden="true" /><span>{selected?.name ?? "Pilih perusahaan"}</span><ChevronsUpDown size={15} aria-hidden="true" />
      </Button>
    </Popover.Trigger>
    <Popover.Portal><Popover.Content className="company-popover" align="end" sideOffset={8}>
      <Command label="Cari perusahaan">
        <Command.Input className="company-search" placeholder="Cari Perusahaan..." />
        <Command.List className="company-list"><Command.Empty className="company-empty">Perusahaan Tidak Ditemukan.</Command.Empty>
          {companies.map((company) => <Command.Item key={company.id} value={company.id}
            keywords={[company.name, company.code ?? ""]} className="company-option" onSelect={() => {
            setOpen(false);
            if (company.id !== current) {
              const search = new URLSearchParams({ company: company.id });
              const section = pageFor(pathname);
              if (section) search.set("next", section.href);
              router.push(`/login?${search}`);
            }
          }}><span>{company.code ? `${company.code} — ` : ""}{company.name}</span>{company.id === current && <Check size={16} aria-label="Dipilih" />}</Command.Item>)}
        </Command.List>
      </Command>
    </Popover.Content></Popover.Portal>
  </Popover.Root>;
}

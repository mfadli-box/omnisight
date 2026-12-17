"use client";

import { useEffect, useState } from "react";
import { SearchableCombobox, type Option } from "@/components/ui/searchable-combobox";
import type { Company } from "@/types/company";
import { companyCodePattern } from "./schema";

type Suggestion = { code: string; name: string };
type Result = { term: string; companies: Suggestion[]; failed?: boolean };

function optionName(company: { code?: string; name: string }) {
  return company.code ? `${company.code} — ${company.name}` : company.name;
}

export function LoginCompanySelect({ companies, value, onChange, invalid, triggerRef }: {
  companies: Company[];
  value: string;
  onChange: (value: string) => void;
  invalid?: boolean;
  triggerRef: React.Ref<HTMLButtonElement>;
}) {
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<Result>();
  const [picked, setPicked] = useState<Option>();
  const term = query.trim();

  useEffect(() => {
    if (!term) return;
    const controller = new AbortController();
    const timeout = setTimeout(async () => {
      try {
        const response = await fetch(`/api/proxy/auth/companies?${new URLSearchParams({ q: term })}`, {
          cache: "no-store", signal: controller.signal,
        });
        if (!response.ok) throw new Error("Pencarian perusahaan gagal");
        const companies: Suggestion[] = await response.json();
        if (!controller.signal.aborted) setResult({ term, companies });
      } catch {
        if (!controller.signal.aborted) setResult({ term, companies: [], failed: true });
      }
    }, 220);
    return () => { clearTimeout(timeout); controller.abort(); };
  }, [term]);

  const current = term && result?.term === term ? result : undefined;
  const options = companies.filter((company) =>
    optionName(company).toLocaleLowerCase("id-ID").includes(term.toLocaleLowerCase("id-ID")));
  const visible = options.map((company) => ({ id: `id:${company.id}`, name: optionName(company) }));
  const knownCodes = new Set(options.map((company) => company.code?.toUpperCase()));
  for (const company of current?.companies ?? []) {
    if (!knownCodes.has(company.code.toUpperCase())) {
      visible.push({ id: `code:${company.code}`, name: optionName(company) });
    }
  }
  if (current?.failed && companyCodePattern.test(term) && !knownCodes.has(term.toUpperCase())) {
    visible.push({ id: `code:${term}`, name: `Gunakan kode ${term.toUpperCase()}` });
  }
  const initial = companies.find((company) => `id:${company.id}` === value);
  const message = !term ? "Ketik kode atau nama perusahaan."
    : !current ? "Mencari perusahaan…"
    : current.failed ? "Pencarian tidak tersedia. Coba masukkan kode perusahaan."
    : term.length === 1 ? "Ketik minimal dua karakter untuk mencari nama." : "Perusahaan tidak ditemukan.";

  return <SearchableCombobox label="Perusahaan" searchPlaceholder="Cari kode atau nama perusahaan…"
    options={visible} value={value} selectedLabel={picked?.id === value ? picked.name : initial && optionName(initial)}
    onSearchChange={setQuery} emptyMessage={message} errorId={invalid ? "login-company-error" : undefined} triggerRef={triggerRef}
    onChange={(id) => { setPicked(visible.find((option) => option.id === id)); onChange(id); }} />;
}

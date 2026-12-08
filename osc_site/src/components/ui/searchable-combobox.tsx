"use client";
import { useId, useState } from "react";
export type Option = { id: string; name: string };
export function SearchableCombobox({ options, value, onChange, label, disabled, emptyLabel }: { options: Option[]; value: string; onChange: (value: string) => void; label: string; disabled?: boolean; emptyLabel?: string }) {
  const [query, setQuery] = useState("");
  const id = useId();
  return <div className="combobox"><label htmlFor={id}>{label}</label><input id={id} disabled={disabled} placeholder="Cari nama…" value={query} onChange={e => setQuery(e.target.value)} /><select aria-label={label} disabled={disabled} value={value} onChange={e => onChange(e.target.value)}><option value="">{emptyLabel ?? `Pilih ${label.toLowerCase()}`}</option>{options.filter(o => o.name.toLowerCase().includes(query.toLowerCase()) || o.id === value).map(o => <option key={o.id} value={o.id}>{o.name}</option>)}</select></div>;
}

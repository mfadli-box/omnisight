"use client";
import { useId, useState } from "react";
export type Option = { id: string; name: string };
export function SearchableCombobox({ options, value, onChange, label }: { options: Option[]; value: string; onChange: (value: string) => void; label: string }) {
  const [query, setQuery] = useState("");
  const id = useId();
  return <div className="combobox"><label htmlFor={id}>{label}</label><input id={id} placeholder="Cari nama…" value={query} onChange={e => setQuery(e.target.value)} /><select aria-label={label} value={value} onChange={e => onChange(e.target.value)}><option value="">Pilih {label.toLowerCase()}</option>{options.filter(o => o.name.toLowerCase().includes(query.toLowerCase()) || o.id === value).map(o => <option key={o.id} value={o.id}>{o.name}</option>)}</select></div>;
}

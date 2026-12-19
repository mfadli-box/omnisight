"use client";

import { Field, FieldLabel } from "@/components/ui/field";
import { TextField } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";

export type AuditFilters = { search: string; start: string; end: string; action: string; module: string };

const actions = ["CREATE", "UPDATE", "DELETE", "LOGIN", "EXECUTE", "AGENT_ENDPOINT_PLANNED", "AGENT_ENDPOINT_CHANGED"];
const modules = ["SM00", "SM01", "SM02", "SM03", "SM04", "MS01", "MS02", "MS03", "GW01", "NM01", "AM05"];

export function AuditFilterBar({ value, onChange }: { value: AuditFilters; onChange: (value: AuditFilters) => void }) {
  const change = (key: keyof AuditFilters, next: string) => onChange({ ...value, [key]: next });
  return <div className="mb-4 grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
    <TextField label="Cari aktor atau resource" type="search" value={value.search} onChange={e => change("search", e.target.value)} />
    <TextField label="Mulai" type="date" value={value.start} max={value.end} onChange={e => change("start", e.target.value)} />
    <TextField label="Sampai" type="date" value={value.end} min={value.start} onChange={e => change("end", e.target.value)} />
    {(["action", "module"] as const).map(key =>
      <Field key={key}>
        <FieldLabel htmlFor={`audit-${key}`}>{key === "action" ? "Aksi" : "Modul"}</FieldLabel>
        <NativeSelect id={`audit-${key}`} value={value[key]} onChange={e => change(key, e.target.value)}>
          <option value="">Semua</option>
          {(key === "action" ? actions : modules).map(item => <option key={item}>{item}</option>)}
        </NativeSelect>
      </Field>
    )}
  </div>;
}

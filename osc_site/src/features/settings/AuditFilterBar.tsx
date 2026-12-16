"use client";
export type AuditFilters = { search: string; start: string; end: string; action: string; module: string };
export function AuditFilterBar({ value, onChange }: { value: AuditFilters; onChange: (value: AuditFilters) => void }) {
  const change = (key: keyof AuditFilters, next: string) => onChange({ ...value, [key]: next });
  return <div className="flex flex-wrap gap-3 p-4">
    <label>Cari aktor atau resource<input className="ml-2 rounded border p-2" value={value.search} onChange={e => change("search", e.target.value)} /></label>
    <label>Mulai<input className="ml-2 rounded border p-2" type="date" value={value.start} onChange={e => change("start", e.target.value)} /></label>
    <label>Sampai<input className="ml-2 rounded border p-2" type="date" value={value.end} onChange={e => change("end", e.target.value)} /></label>
    <label>Aksi<select className="ml-2 rounded border p-2" value={value.action} onChange={e => change("action", e.target.value)}><option value="">Semua</option>{["CREATE","UPDATE","DELETE","LOGIN","EXECUTE"].map(x => <option key={x}>{x}</option>)}</select></label>
    <label>Modul<select className="ml-2 rounded border p-2" value={value.module} onChange={e => change("module", e.target.value)}><option value="">Semua</option>{["SM00","SM01","SM02","SM03","GW01","NM01","AM05"].map(x => <option key={x}>{x}</option>)}</select></label>
  </div>;
}

"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { ColumnDef, flexRender, getCoreRowModel, getPaginationRowModel, useReactTable } from "@tanstack/react-table";
import { useTenant } from "@/context/TenantContext";
import { loadAudit } from "@/services/audit";
import { auditActions, type AuditRow } from "@/validations/audit.schema";

const uuid = /[a-f\d]{8}(?:-[a-f\d]{4}){3}-[a-f\d]{12}/gi;
const readable = (text: string) => text.replace(uuid, "[referensi]");
const actor = (row: AuditRow) => readable(row.user_name || "Tidak tercatat");
const moduleName = (row: AuditRow) => readable(row.menu_code || row.resource_name);
const button = "rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-medium disabled:opacity-50";
const dateFormat = new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeStyle: "medium" });

function exportRows(rows: AuditRow[]) {
  const fields = rows.map(row => ({
    created_at: row.created_at, user_name: actor(row), module: moduleName(row),
    action: row.action, old_values: row.old_values, new_values: row.new_values,
  }));
  const url = URL.createObjectURL(new Blob([readable(JSON.stringify(fields, null, 2))], { type: "application/json" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = "audit-trail.json";
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function comparableJson(value: unknown) {
  return JSON.stringify(value, (_key, item) => {
    if (item === null || typeof item !== "object" || Array.isArray(item)) return item;
    return Object.fromEntries(Object.keys(item).sort().map(key => [key, item[key]]));
  });
}

function Inspection({ row, close }: { row: AuditRow; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  const keys = Object.keys({ ...row.old_values, ...row.new_values }).sort();
  const changed = keys.filter(key => comparableJson(row.old_values?.[key]) !== comparableJson(row.new_values?.[key]));
  return <dialog ref={dialog} onClose={close} aria-labelledby="inspection-title"
    className="max-h-[85vh] w-[min(54rem,94vw)] overflow-auto rounded-xl p-5 backdrop:bg-slate-900/50">
    <header className="mb-4 flex items-center justify-between gap-2">
      <h2 id="inspection-title" className="section-title">Rincian perubahan</h2>
      <button className={button} onClick={() => dialog.current?.close()}>Tutup</button>
    </header>
    <p>{row.action} · {moduleName(row)} · {actor(row)}</p>
    <p className="my-3 text-sm">Kolom yang terlihat berubah: {changed.map(readable).join(", ") || "Tidak ada"}</p>
    <div className="grid gap-3 sm:grid-cols-2">
      {(["old_values", "new_values"] as const).map((key, i) => <section key={key} className="min-w-0">
        <h3 className="label">{i ? "Sesudah" : "Sebelum"}</h3>
        <pre className="overflow-auto rounded-md bg-slate-100 p-3 text-xs">{readable(JSON.stringify(row[key], null, 2))}</pre>
      </section>)}
    </div>
  </dialog>;
}

const columns: ColumnDef<AuditRow>[] = [
  { header: "Waktu", accessorFn: row => dateFormat.format(new Date(row.created_at)) },
  { header: "Pengguna", accessorFn: actor },
  { header: "Modul", accessorFn: moduleName },
  { header: "Aksi", accessorKey: "action" },
];

export default function AuditExplorer() {
  const { data: tenant } = useTenant();
  const [rows, setRows] = useState<AuditRow[]>([]);
  const [status, setStatus] = useState("loading");
  const [attempt, setAttempt] = useState(0);
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [user, setUser] = useState("");
  const [module, setModule] = useState("");
  const [action, setAction] = useState("");
  const [selected, setSelected] = useState<AuditRow | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    setStatus("loading");
    loadAudit(controller.signal, tenant?.scope ?? null).then(data => {
      if (controller.signal.aborted) return;
      setRows(data.sort((a, b) => Date.parse(b.created_at) - Date.parse(a.created_at)));
      setStatus("ready");
    }).catch(error => { if (!controller.signal.aborted) setStatus(error.message); });
    return () => controller.abort();
  }, [attempt, tenant]);
  const filtered = useMemo(() => rows.filter(row => {
    const time = new Date(row.created_at);
    const day = [time.getFullYear(), String(time.getMonth() + 1).padStart(2, "0"), String(time.getDate()).padStart(2, "0")].join("-");
    return (!start || day >= start) && (!end || day <= end) && actor(row).toLowerCase().includes(user.trim().toLowerCase())
      && (!module || moduleName(row) === module) && (!action || row.action === action);
  }), [rows, start, end, user, module, action]);
  const table = useReactTable({ data: filtered, columns, getCoreRowModel: getCoreRowModel(), getPaginationRowModel: getPaginationRowModel() });
  const invalid = Boolean(start && end && end < start);
  return <main className="mx-auto max-w-6xl space-y-5 p-4 sm:p-8">
    <header className="flex flex-wrap items-center justify-between gap-3">
      <h1 className="text-3xl font-semibold">Audit Trail</h1>
      <button className={button} disabled={status !== "ready" || !filtered.length} onClick={() => exportRows(filtered)}>Ekspor JSON</button>
    </header>
    <section aria-label="Filter audit" className="panel grid gap-4 sm:grid-cols-2 lg:grid-cols-5">
      <label>Dari tanggal<input className="field" type="date" value={start} max={end} onChange={e => setStart(e.target.value)} /></label>
      <label>Sampai tanggal<input className="field" type="date" value={end} min={start} onChange={e => setEnd(e.target.value)} /></label>
      <label>Pengguna<input className="field" type="search" placeholder="Cari nama" value={user} onChange={e => setUser(e.target.value)} /></label>
      <label>Modul<select className="field" value={module} onChange={e => setModule(e.target.value)}>
        <option value="">Semua modul</option>{Array.from(new Set(rows.map(moduleName))).sort().map(m => <option key={m}>{m}</option>)}
      </select></label>
      <label>Aksi<select className="field" value={action} onChange={e => setAction(e.target.value)}>
        <option value="">Semua aksi</option>{auditActions.map(a => <option key={a}>{a}</option>)}
      </select></label>
    </section>
    <section className="panel" aria-label="Hasil audit">
      {status === "loading" ? <p role="status">Memuat riwayat audit…</p> : status !== "ready" ? <div role="alert">{status} <button className={button} onClick={() => setAttempt(n => n + 1)}>Coba lagi</button> <a href="/login" className="underline">Masuk</a></div>
        : invalid ? <p role="alert">Tanggal akhir harus sama atau setelah tanggal awal.</p>
        : !filtered.length ? <p role="status">Tidak ada riwayat audit yang sesuai.</p>
        : <><div className="overflow-x-auto"><table className="master-table">
          <caption className="sr-only">Mutasi data dari yang terbaru</caption>
          <thead>{table.getHeaderGroups().map(group => <tr key={group.id}>{group.headers.map(h => <th key={h.id}>{flexRender(h.column.columnDef.header, h.getContext())}</th>)}<th>Rincian</th></tr>)}</thead>
          <tbody>{table.getRowModel().rows.map(row => <tr key={row.id}>{row.getVisibleCells().map(cell =>
            <td key={cell.id}>{flexRender(cell.column.columnDef.cell, cell.getContext())}</td>)}<td>
            <button className={button} onClick={() => setSelected(row.original)}>Periksa</button></td></tr>)}</tbody>
        </table></div>
        <footer className="mt-4 flex flex-wrap items-center gap-3 text-sm">
          <p className="mr-auto">{filtered.length} entri · Halaman {table.getState().pagination.pageIndex + 1} dari {table.getPageCount()}</p>
          <button className={button} disabled={!table.getCanPreviousPage()} onClick={() => table.previousPage()}>Sebelumnya</button>
          <button className={button} disabled={!table.getCanNextPage()} onClick={() => table.nextPage()}>Berikutnya</button>
        </footer></>}
    </section>
    {selected && <Inspection row={selected} close={() => setSelected(null)} />}
  </main>;
}

"use client";

import { useEffect, useState } from "react";
import { flexRender, getCoreRowModel, useReactTable, type ColumnDef } from "@tanstack/react-table";
import { useTenant } from "@/context/TenantContext";
import { readThreats } from "@/services/threats";
import type { Threat } from "@/validations/threats.schema";
import { ThreatMap } from "./ThreatMap";
import { WafRules } from "./WafRules";

const safeText = (value: string) => value.replace(/[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}/gi, "[referensi]");
const kinds: Record<string, string> = { SQLI_ATTEMPT: "SQL injection", XXE_ATTEMPT: "XXE", BRUTE_FORCE: "Brute force", BRUTE_FORCE_ATTEMPT: "Brute force" };
const columns: ColumnDef<Threat>[] = [
  { header: "Waktu", accessorFn: row => new Date(row.timestamp).toLocaleString("id-ID") },
  { header: "Jenis", accessorFn: row => Object.hasOwn(kinds, row.event_type) ? kinds[row.event_type] : safeText(row.event_type) },
  { header: "Tingkat", accessorFn: row => safeText(row.severity) },
  { header: "IP sumber", accessorKey: "source_ip" },
  { header: "Rute", accessorFn: row => row.route ? safeText(row.route.split(/[?#]/, 1)[0]) : "—" },
  { header: "Tindakan", accessorFn: row => safeText(row.action) },
];

export function ThreatGuard() {
  const { data, busy, error, profileUnavailable } = useTenant();
  const permission = data?.profile.permissions.find(item => item.sub_module_code === "SE02");
  if (busy) return <p role="status">Memuat akses SIEM…</p>;
  if (error && !profileUnavailable) return <p role="alert">{error}</p>;
  return <Feed key={data?.scope.company_id ?? "global"} canUpdate={permission?.can_update ?? false} />;
}

function Feed({ canUpdate }: { canUpdate: boolean }) {
  const [events, setEvents] = useState<Threat[] | null>(null);
  const [updated, setUpdated] = useState("");
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const next = await readThreats(controller.signal);
        if (controller.signal.aborted) return;
        setEvents(next);
        setUpdated(new Date().toLocaleTimeString("id-ID"));
        setError("");
      } catch (cause) {
        if (controller.signal.aborted) return;
        setEvents(null);
        setUpdated("");
        setError(cause instanceof Error && cause.name === "Error" ? cause.message : "Feed insiden gagal dimuat.");
      } finally {
        if (!controller.signal.aborted) timer = setTimeout(poll, 5000);
      }
    }
    void poll();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [revision]);
  const table = useReactTable({ data: events ?? [], columns, getCoreRowModel: getCoreRowModel() });
  return <main className="space-y-5 p-4 md:p-6">
    <header><h1 className="text-2xl font-semibold">SIEM &amp; Threat Guard</h1></header>
    <div className="grid items-start gap-4 lg:grid-cols-[3fr_2fr]">
      {events ? <ThreatMap events={events} /> : <section className="panel"><h2 className="section-title">Peta asal IP sumber</h2>
        <p>{error ? "Data lokasi belum tersedia." : "Memuat lokasi…"}</p></section>}
      <WafRules canUpdate={canUpdate} />
    </div>
    <section className="panel space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="section-title">Feed insiden keamanan</h2>
        <button className="rounded border px-3 py-2" onClick={() => setRevision(n => n + 1)}>Muat ulang</button>
      </div>
      {error ? <p role="alert">{error}</p> : events === null ? <p role="status">Memuat insiden…</p> : <>
        <p className="text-sm">Pembaruan terakhir {updated} · Diperiksa setiap 5 detik</p>
        {events.length === 0 ? <p>Belum ada insiden keamanan.</p> : <div className="overflow-x-auto">
          <table aria-label="Insiden keamanan terbaru" className="master-table">
            <thead>{table.getHeaderGroups().map(group => <tr key={group.id}>{group.headers.map(header =>
              <th key={header.id} scope="col">{flexRender(header.column.columnDef.header, header.getContext())}</th>)}</tr>)}</thead>
            <tbody>{table.getRowModel().rows.map(row => <tr key={row.id}>{row.getVisibleCells().map(cell =>
              <td className="max-w-xs break-words" key={cell.id}>{flexRender(cell.column.columnDef.cell, cell.getContext())}</td>)}</tr>)}</tbody>
          </table></div>}
      </>}
    </section>
  </main>;
}

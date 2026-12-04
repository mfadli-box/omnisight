"use client";

import { useEffect, useState } from "react";
import { createColumnHelper, flexRender, getCoreRowModel, useReactTable } from "@tanstack/react-table";
import { useTenant } from "@/context/TenantContext";
import { forceSync, loadQueue } from "@/services/work-log";
import type { QueueRow } from "@/validations/work-log.schema";
import ReportViewer from "./ReportViewer";

const button = "rounded border px-3 py-2 text-sm font-medium disabled:opacity-50";
const column = createColumnHelper<QueueRow>();
const dates = new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeStyle: "short" });
const labels = { PENDING: "Menunggu", FAILED: "Gagal", SYNCED: "Tersinkron", IN_PROGRESS: "Sedang dikirim" };

export default function WorkLogDashboard() {
  const scope = useTenant().data?.scope ?? null;
  const [page, setPage] = useState(0);
  const [revision, setRevision] = useState(0);
  const [result, setResult] = useState<Awaited<ReturnType<typeof loadQueue>> | null>(null);
  const [error, setError] = useState("");
  const [feedback, setFeedback] = useState("");
  const [sending, setSending] = useState(false);
  const [selected, setSelected] = useState<QueueRow | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    setError("");
    setResult(null);
    loadQueue(scope, page, controller.signal).then(next => {
      if (!controller.signal.aborted) setResult(next);
    }).catch(cause => {
      if (!controller.signal.aborted) setError(cause instanceof Error ? cause.message : "Antrean gagal dimuat.");
    });
    return () => controller.abort();
  }, [scope, page, revision]);

  async function sync(row: QueueRow) {
    if (!row.queue_id || sending) return;
    setSending(true);
    setFeedback("");
    try {
      await forceSync(scope, row.queue_id);
      setFeedback("Permintaan sinkronisasi diterima untuk " + row.task_title + ".");
      setRevision(value => value + 1);
    } catch (cause) {
      setFeedback(cause instanceof Error ? cause.message : "Permintaan sinkronisasi gagal.");
    } finally {
      setSending(false);
    }
  }
  const columns = [
    column.accessor("task_title", { header: "Laporan", cell: ({ row }) =>
      <button className="text-left font-medium text-teal-800 underline" onClick={() => setSelected(row.original)}>
        {row.original.task_title}<span className="block text-xs font-normal">{row.original.doc_path}</span>
      </button> }),
    column.accessor("sync_status", { header: "Status", cell: ({ getValue }) => {
      const status = getValue();
      return status ? labels[status] : "Belum masuk antrean";
    } }),
    column.accessor("retry_count", { header: "Jumlah percobaan ulang" }),
    column.accessor("next_retry_at", { header: "Jadwal berikutnya", cell: ({ getValue }) => {
      const date = getValue();
      return date ? dates.format(new Date(date)) : "—";
    } }),
    column.display({ id: "actions", header: "Tindakan", cell: ({ row }) =>
      result?.can_execute && ["PENDING","FAILED"].includes(row.original.sync_status ?? "") ?
        <button className={button} disabled={sending} onClick={() => sync(row.original)}>Force Sync</button> : "—" }),
  ];
  const table = useReactTable({ data: result?.data ?? [], columns, getCoreRowModel: getCoreRowModel() });
  return <section className="panel space-y-4">
    <header className="flex flex-wrap items-center justify-between gap-3">
      <div><h1 className="text-2xl font-semibold">Laporan kerja AI</h1><p className="text-sm text-slate-600">Antrean sinkronisasi Directus</p></div>
      <button className={button} onClick={() => setRevision(value => value + 1)}>Perbarui antrean</button>
    </header>
    {feedback && <p role="status">{feedback}</p>}
    {error ? <p role="alert">{error}</p> : !result ? <p role="status">Memuat antrean…</p> :
      !result.data.length ? <p>Belum ada laporan pada halaman ini.</p> :
        <div className="overflow-x-auto"><table className="master-table">
          <thead>{table.getHeaderGroups().map(group => <tr key={group.id}>{group.headers.map(header =>
            <th key={header.id} scope="col">{flexRender(header.column.columnDef.header, header.getContext())}</th>)}</tr>)}</thead>
          <tbody>{table.getRowModel().rows.map(row => <tr key={row.id}>{row.getVisibleCells().map(cell =>
            <td key={cell.id}>{flexRender(cell.column.columnDef.cell, cell.getContext())}</td>)}</tr>)}</tbody>
        </table></div>}
    {(page > 0 || result?.has_more) && <nav aria-label="Halaman antrean" className="flex items-center gap-3">
      <button className={button} disabled={!page} onClick={() => setPage(page - 1)}>Sebelumnya</button>
      <span>Halaman {page + 1}</span>
      <button className={button} disabled={!result?.has_more} onClick={() => setPage(page + 1)}>Berikutnya</button>
    </nav>}
    {selected && <ReportViewer row={selected} scope={scope} close={() => setSelected(null)} />}
  </section>;
}

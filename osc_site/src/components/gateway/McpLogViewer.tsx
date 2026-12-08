"use client";
import { useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import { DataTable } from "@/components/ui/data-table/DataTable";
import { SettingsDialog } from "@/components/settings/SettingsUi";
import type { Log } from "./types";

export function McpLogViewer({ logs }: { logs: Log[] }) {
  const [detail, setDetail] = useState<Log>();
  const [date, setDate] = useState("");
  const [status, setStatus] = useState("");
  const columns: ColumnDef<Log>[] = [
    { accessorKey: "created_at", header: "Waktu", cell: ({ row }) => new Date(row.original.created_at).toLocaleString("id-ID") },
    { accessorKey: "tool_id", header: "Tool ID" },
    { accessorKey: "response_status", header: "HTTP", cell: ({ row }) => row.original.response_status ?? "Dalam proses" },
    { accessorKey: "duration_ms", header: "Durasi (ms)", cell: ({ row }) => row.original.duration_ms ?? "—" },
    { id: "detail", header: "Detail", cell: ({ row }) => <button className="table-action" onClick={() => setDetail(row.original)}>Lihat</button> },
  ];
  const visible = logs.filter((entry) => (!date || entry.created_at.slice(0, 10) === date) && (!status || String(entry.response_status) === status));
  return <div><div className="flex flex-wrap gap-4"><label>Tanggal <input type="date" value={date} onChange={(event) => setDate(event.target.value)} /></label><label>Status HTTP <input type="number" placeholder="Semua" value={status} onChange={(event) => setStatus(event.target.value)} /></label></div>
    <DataTable columns={columns} data={visible} filename="mcp-logs" canExport={false} />
    {detail && <SettingsDialog title="Detail eksekusi" description="Payload yang tercatat dan status respons" busy={false} close={() => setDetail(undefined)}><pre className="overflow-auto">{JSON.stringify(detail, null, 2)}</pre></SettingsDialog>}
  </div>;
}

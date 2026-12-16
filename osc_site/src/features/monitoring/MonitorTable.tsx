"use client";
import type { ColumnDef } from "@tanstack/react-table";
import { DataTable } from "@/components/ui/data-table";
import { UptimeBars } from "./UptimeBarChart";
import type { Monitor, Metrics } from "./types";
export function MonitorTable({ monitors, metrics, detail, edit }: { monitors: Monitor[]; metrics: Record<string, Metrics>; detail: (m: Monitor) => void; edit: (m: Monitor) => void }) {
 const columns: ColumnDef<Monitor>[] = [
 { accessorKey: "name", header: "Layanan" }, { accessorKey: "type", header: "Tipe" },
 { id: "status", header: "Status", accessorFn: m => !m.is_active ? "Nonaktif" : metrics[m.monitor_id]?.latest_check == null ? "Tidak diketahui" : metrics[m.monitor_id].latest_check?.is_up ? "UP" : "DOWN", cell: ({getValue}) => { const value = String(getValue()); return <span><span className={value === "UP" ? "text-green-600" : value === "DOWN" ? "text-red-600" : "text-gray-400"}>●</span> {value}</span>; } },
 { id: "uptime", header: "30 hari", accessorFn: m => metrics[m.monitor_id]?.uptime_percentage ?? null, cell: ({row}) => <div><UptimeBars metrics={metrics[row.original.monitor_id]}/>{metrics[row.original.monitor_id]?.uptime_percentage?.toFixed(2) ?? "—"}%</div> },
 { id: "actions", header: "Aksi", cell: ({row}) => <div className="flex gap-3"><button className="text-blue-600" onClick={() => detail(row.original)}>Detail</button><button className="text-blue-600" onClick={() => edit(row.original)}>Ubah</button></div> } ];
 return <DataTable columns={columns} data={monitors} filename="monitor" />;
}

"use client";
import type { ColumnDef } from "@tanstack/react-table";
import { DataTable } from "@/components/ui/data-table";
import { UptimeBars } from "./UptimeBarChart";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { monitorStatus, type Monitor, type Metrics } from "./types";
export function MonitorTable({ monitors, metrics, detail, edit }: { monitors: Monitor[]; metrics: Record<string, Metrics>; detail: (m: Monitor) => void; edit: (m: Monitor) => void }) {
 const columns: ColumnDef<Monitor>[] = [
 { accessorKey: "name", header: "Layanan" }, { accessorKey: "type", header: "Tipe" },
 { id: "status", header: "Status", accessorFn: m => monitorStatus(m, metrics[m.monitor_id]),
   cell: ({ getValue }) => {
     const value = String(getValue());
     return <Badge className={value === "UP" ? "bg-green-500/15" : value === "DOWN" ? "bg-red-500/15" : "bg-gray-500/15"}>{value}</Badge>;
   } },
 { id: "uptime", header: "30 hari", accessorFn: m => metrics[m.monitor_id]?.uptime_percentage ?? null, cell: ({row}) => <div className="flex items-center gap-2"><UptimeBars metrics={metrics[row.original.monitor_id]}/>{metrics[row.original.monitor_id]?.uptime_percentage?.toFixed(2) ?? "—"}%</div> },
 { id: "actions", header: "Aksi", cell: ({row}) => <div className="flex gap-3"><Button variant="outline" onClick={() => detail(row.original)}>Detail</Button><Button variant="outline" onClick={() => edit(row.original)}>Ubah</Button></div> } ];
 return <DataTable columns={columns} data={monitors} filename="monitor" />;
}

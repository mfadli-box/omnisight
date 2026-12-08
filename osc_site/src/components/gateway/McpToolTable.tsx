"use client";
import { type ColumnDef } from "@tanstack/react-table";
import { DataTable } from "@/components/ui/data-table/DataTable";
import { StatusBadge } from "@/components/settings/SettingsUi";
import type { Tool } from "./types";

export function McpToolTable({ tools, edit, test }: { tools: Tool[]; edit: (tool: Tool) => void; test: (tool: Tool) => void }) {
  const columns: ColumnDef<Tool>[] = [
    { accessorKey: "tool_name", header: "Nama tool" },
    { accessorKey: "endpoint_url", header: "Endpoint URL" },
    { accessorKey: "auth_type", header: "Autentikasi" },
    { accessorKey: "rate_limit_per_min", header: "Batas / menit" },
    { id: "status", header: "Status", accessorFn: (row) => row.is_active ? "Aktif" : "Inaktif", cell: ({ row }) => <StatusBadge active={row.original.is_active} /> },
    { id: "actions", header: "Aksi", cell: ({ row }) => <div className="flex gap-2"><button className="table-action" onClick={() => test(row.original)}>Uji</button><button className="table-action" onClick={() => edit(row.original)}>Edit</button></div> },
  ];
  return <DataTable columns={columns} data={tools} filename="mcp-tools" canExport={false} />;
}

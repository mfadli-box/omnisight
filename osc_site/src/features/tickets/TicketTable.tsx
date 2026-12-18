"use client";
import Link from "next/link";
import type { ColumnDef } from "@tanstack/react-table";
import { CellText, DataTable } from "@/components/ui/data-table";
import { label, sla, type Ticket } from "./types";

export function TicketTable({ tickets, names }: { tickets: Ticket[]; names: Record<string,string> }) {
  const columns: ColumnDef<Ticket>[] = [
    {accessorKey:"ticket_number", header:"Nomor", cell:({row}) => <Link className="text-blue-700 underline" href={`/tickets/${row.original.ticket_id}`}>{row.original.ticket_number}</Link>},
    {accessorKey:"title", header:"Judul"},
    {accessorKey:"category", header:"Kategori", cell:({getValue}) => <CellText>{label(getValue<string>())}</CellText>},
    {id:"reporter", accessorFn: row => names[row.reporter_user_id] ?? "Pengguna", header:"Pemohon"},
    {accessorKey:"priority", header:"Prioritas"},
    {accessorKey:"status", header:"Status", cell:({getValue}) => <CellText>{label(getValue<string>())}</CellText>},
    {id:"sla", accessorFn: row => sla(row), header:"SLA", cell:({row}) => <span className={row.original.is_sla_breached || (Date.now() > Date.parse(row.original.resolution_due_at) && !["RESOLVED","CLOSED"].includes(row.original.status)) ? "font-semibold text-red-700" : "text-emerald-700"}>{sla(row.original)}</span>},
    {accessorKey:"created_at", header:"Dibuat", cell:({getValue}) => new Date(getValue<string>()).toLocaleString("id-ID")},
    {id:"action", header:"Aksi", enableColumnFilter:false, enableSorting:false, cell:({row}) => <Link className="text-blue-700 underline" href={`/tickets/${row.original.ticket_id}`}>Detail</Link>},
  ];
  return <DataTable columns={columns} data={tickets} filename="tiket"/>;
}

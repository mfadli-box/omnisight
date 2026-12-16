"use client";
import type { ColumnDef } from "@tanstack/react-table";
import { DataTable } from "@/components/ui/data-table";
import { money, units, type Rental } from "./types";

export function DigisignRentalTable({ rentals }: { rentals: Rental[] }) {
  const columns: ColumnDef<Rental>[] = [
    { accessorKey: "store_id", header: "Kode toko" },
    { accessorKey: "vendor_name", header: "Vendor" },
    { accessorKey: "monthly_fee", header: "Sewa bulanan", cell: ({row}) => money(units(row.original.monthly_fee), row.original.currency) },
    { accessorKey: "contract_start", header: "Mulai" },
    { accessorKey: "contract_end", header: "Berakhir" },
    { accessorKey: "next_billing_date", header: "Tagihan berikutnya", cell: ({getValue}) => getValue<string | null>() ?? "—" },
    { accessorKey: "payment_status", header: "Status", cell: ({getValue}) => { const status = getValue<string>(); return <span className={`rounded-full px-2 py-1 text-xs ${status === "PAID" ? "bg-green-100 text-green-800" : status === "OVERDUE" ? "bg-red-100 text-red-800" : "bg-amber-100 text-amber-800"}`}>{status === "PENDING" ? "DUE" : status}</span>; } },
  ];
  return <DataTable columns={columns} data={rentals} filename="sewa-digisign"/>;
}

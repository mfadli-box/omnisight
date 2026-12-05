"use client";

import { useMemo, useState } from "react";
import { flexRender, getCoreRowModel, useReactTable, type ColumnDef } from "@tanstack/react-table";
import type { Inventory } from "@/validations/hardware.schema";

type Row = { id: string; category: string; name: string; serial: string; reference: string; status: string };
const columns: ColumnDef<Row>[] = [
  { accessorKey: "category", header: "Kategori" },
  { accessorKey: "name", header: "Perangkat" },
  { accessorKey: "serial", header: "Nomor seri", cell: info => info.getValue<string>() || "—" },
  { accessorKey: "reference", header: "Tag / slot / nomor telepon" },
  { accessorKey: "status", header: "Status" },
];

export function InventoryTable({ inventory }: { inventory: Inventory }) {
  const [query, setQuery] = useState("");
  const data = useMemo(() => {
    const rows: Row[] = [
      ...inventory.assets.map(a => ({ id: "asset-" + a.asset_id, category: a.category_name,
        name: a.asset_name, serial: a.serial_number, reference: a.asset_tag, status: a.status })),
      ...inventory.pos.map(p => ({ id: "pos-" + p.id, category: "POS PC", name: p.pc_model,
        serial: "", reference: p.pos_slot, status: p.is_active ? "Aktif" : "Nonaktif" })),
      ...inventory.telephony.map(t => ({ id: "tel-" + t.id, category: "Telephony", name: t.phone_type,
        serial: "", reference: t.phone_number, status: t.is_active ? "Aktif" : "Nonaktif" })),
    ];
    const needle = query.trim().toLowerCase();
    return rows.filter(row => row.serial.toLowerCase().includes(needle));
  }, [inventory, query]);
  const table = useReactTable({ columns, data, getRowId: row => row.id, getCoreRowModel: getCoreRowModel() });
  return <section className="panel space-y-4">
    <h2 className="section-title">Perangkat toko</h2>
    <label className="label max-w-sm">Cari nomor seri
      <input type="search" className="field mt-1" value={query} onChange={e => setQuery(e.target.value)} />
    </label>
    {data.length ? <div className="overflow-x-auto"><table aria-label="Inventaris perangkat toko" className="master-table">
      <thead>{table.getHeaderGroups().map(group => <tr key={group.id}>{group.headers.map(header =>
        <th key={header.id} scope="col">{flexRender(header.column.columnDef.header, header.getContext())}</th>)}</tr>)}</thead>
      <tbody>{table.getRowModel().rows.map(row => <tr key={row.id}>{row.getVisibleCells().map(cell =>
        <td key={cell.id}>{flexRender(cell.column.columnDef.cell, cell.getContext())}</td>)}</tr>)}</tbody>
    </table></div> : <p role="status">{query.trim() ? "Nomor seri tidak ditemukan." : "Belum ada perangkat di toko ini."}</p>}
  </section>;
}

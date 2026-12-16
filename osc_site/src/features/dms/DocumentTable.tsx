"use client";
import type { ColumnDef } from "@tanstack/react-table";
import { DataTable } from "@/components/ui/data-table";
import type { Document, History } from "./types";

export function DocumentTable({ documents, versions, owners, action }: { documents: Document[]; versions: Record<string, History>; owners: Record<string, string>; action: (kind: string, doc: Document) => void }) {
  const columns: ColumnDef<Document>[] = [
    { accessorKey: "doc_number", header: "Nomor dokumen" },
    { accessorKey: "title", header: "Judul" },
    { accessorKey: "category", header: "Kategori" },
    { id: "version", header: "Versi aktif", accessorFn: d => versions[d.doc_id]?.version_number ?? "—", cell: ({getValue}) => <span className="rounded-full bg-blue-50 px-2 py-1 text-blue-700">{getValue<string>() === "—" ? "—" : `v${getValue<string>()}`}</span> },
    { id: "owner", header: "Pemilik", accessorFn: d => owners[d.owner_user_id] ?? "Tidak tersedia" },
    { accessorKey: "status", header: "Status", cell: ({getValue}) => <span className="rounded-full bg-slate-100 px-2 py-1 text-xs font-medium text-slate-700">{getValue<string>().replaceAll("_", " ")}</span> },
    { id: "updated", header: "Diperbarui", accessorFn: d => versions[d.doc_id]?.created_at ?? d.created_at, cell: ({getValue}) => new Date(getValue<string>()).toLocaleDateString("id-ID") },
    { id: "actions", header: "Aksi", enableSorting: false, enableColumnFilter: false, cell: ({row}) => <select aria-label={`Aksi ${row.original.title}`} className="rounded border bg-transparent p-1" value="" onChange={e => { if (e.target.value) action(e.target.value, row.original); }}><option value="">Pilih aksi</option><option value="preview">Preview</option><option value="history">History</option><option value="upload">Upload New Version</option><option value="approve">Approve / Reject</option><option value="download">Download</option></select> },
  ];
  return <DataTable columns={columns} data={documents} filename="dokumen" />;
}

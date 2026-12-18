"use client";

import { useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import { Download, Trash2 } from "lucide-react";
import { z } from "zod";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/components/ui/data-table";
import { SettingsDialog, SettingsError, SettingsSkeleton } from "@/features/settings/SettingsUi";
import { useSettingsResource } from "@/features/settings/useSettingsResource";
import { apiClient } from "@/lib/api-client";

const path = "siem/blacklist-archives";
const archive = z.object({
  archive_id: z.string().uuid(), first_at: z.string(), last_at: z.string(),
  created_at: z.string(), row_count: z.number().int().positive(), sha256: z.string().regex(/^[a-f0-9]{64}$/),
});
const schema = z.object({ items: z.array(archive), total: z.number().int().nonnegative() });
type Archive = z.infer<typeof archive>;
const date = (value: string) => new Date(value).toLocaleString("id-ID", { timeZone: "Asia/Jakarta" });
const filename = (row: Archive) => `blacklist-${row.archive_id}.xlsx`;

export function BlacklistArchives({ company }: { company: string }) {
  const [page, setPage] = useState(1);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [target, setTarget] = useState<Archive>();
  const files = useSettingsResource(company, `${path}?page=${page}&page_size=100`, schema.parse);
  const headers = { "X-Company-ID": company };

  async function download(row: Archive) {
    setBusy(true);
    setError("");
    try {
      const response = await fetch(`/api/proxy/${path}/${row.archive_id}/download`, { headers, cache: "no-store" });
      if (!response.ok || !response.headers.get("content-type")?.includes("spreadsheetml.sheet")) throw new Error();
      const link = document.createElement("a");
      link.href = URL.createObjectURL(await response.blob());
      link.download = filename(row);
      link.click();
      window.setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    } catch {
      setError("Unduhan gagal. Periksa izin ekspor SIEM dan ketersediaan arsip.");
    } finally { setBusy(false); }
  }

  async function remove(row: Archive) {
    setBusy(true);
    setError("");
    try {
      await apiClient(`${path}/${row.archive_id}`, { method: "DELETE", headers });
      setTarget(undefined);
      if (page > 1 && files.data?.items.length === 1) setPage(page - 1);
      else files.refresh();
    } catch {
      setError("Penghapusan gagal. Periksa izin hapus SIEM dan koneksi RustFS.");
    } finally { setBusy(false); }
  }

  const columns: ColumnDef<Archive>[] = [
    { id: "file", header: "Berkas Excel", accessorFn: filename },
    { accessorKey: "created_at", header: "Diarsipkan (WIB)", cell: ({ row }) => date(row.original.created_at) },
    { id: "period", header: "Periode (WIB)", accessorFn: row => `${date(row.first_at)} – ${date(row.last_at)}` },
    { accessorKey: "row_count", header: "Baris" },
    { accessorKey: "sha256", header: "SHA-256" },
    { id: "actions", header: "Aksi", cell: ({ row }) => <div className="flex gap-2">
      <Button variant="outline" disabled={busy} onClick={() => void download(row.original)}><Download />Unduh</Button>
      <Button variant="destructive" disabled={busy} onClick={() => { setError(""); setTarget(row.original); }}><Trash2 />Hapus</Button>
    </div> },
  ];
  if (files.failed) return <SettingsError message="Arsip tidak tersedia. Periksa izin lihat SIEM." retry={files.refresh} />;
  if (!files.data) return <SettingsSkeleton />;
  const close = () => { setTarget(undefined); setError(""); };
  return <>
    <div className="studio-section-heading mb-4">
      <div><h2>Arsip Blacklist</h2><p>Log IP yang diblokir, diarsipkan saat rotasi atau pergantian hari UTC.</p></div>
      <Button variant="outline" onClick={files.refresh} disabled={busy}>Muat ulang</Button>
    </div>
    {error && !target && <p role="alert">{error}</p>}
    <DataTable columns={columns} data={files.data.items} canExport={false} emptyMessage="Belum ada arsip blacklist." />
    {(files.data.total > 100 || page > 1) && <div className="flex gap-2 mt-4">
      <Button disabled={page === 1} onClick={() => setPage(page - 1)}>Kelompok sebelumnya</Button>
      <Button disabled={page * 100 >= files.data.total} onClick={() => setPage(page + 1)}>Kelompok berikutnya</Button>
    </div>}
    {target && <SettingsDialog title="Hapus arsip blacklist?" description="Berkas Excel akan dihapus dari RustFS. Log sumber dan jejak audit tetap disimpan." busy={busy} close={close}>
      <p className="break-all">{filename(target)}</p>
      {error && <p role="alert">{error}</p>}
      <div className="mt-4 flex justify-end gap-2">
        <Button variant="outline" disabled={busy} onClick={close}>Batal</Button>
        <Button variant="destructive" disabled={busy} onClick={() => void remove(target)}>Hapus permanen</Button>
      </div>
    </SettingsDialog>}
  </>;
}

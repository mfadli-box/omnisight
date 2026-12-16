"use client";
import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { apiClient } from "@/lib/api-client";
import type { Document } from "./types";

export function UploadDocumentDialog({ document, close, saved }: { document: Document | null; close: () => void; saved: () => void }) {
  const [created, setCreated] = useState<Document | null>(document);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault(); setBusy(true); setError("");
    const form = new FormData(event.currentTarget);
    try {
      let target = created;
      if (!target) {
        target = await apiClient<Document>("dms/documents", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ title: form.get("title"), category: form.get("category"), dept_code: form.get("dept_code") }) });
        setCreated(target);
      }
      const upload = new FormData();
      upload.set("file", form.get("file") as File);
      upload.set("revision", String(form.get("revision")));
      upload.set("change_log", String(form.get("change_log") ?? ""));
      await apiClient(`dms/documents/${target.doc_id}/versions`, { method: "POST", body: upload });
      saved(); close();
    } catch { setError(created ? "Unggahan gagal. Anda dapat mencoba lagi." : "Penyimpanan gagal. Jika dokumen sudah terdaftar, coba unggah dari tabel."); saved(); }
    finally { setBusy(false); }
  }
  return <Dialog.Root open onOpenChange={open => !open && !busy && close()}><Dialog.Portal><Dialog.Overlay className="fixed inset-0 z-40 bg-black/50"/><Dialog.Content className="fixed left-1/2 top-1/2 z-50 max-h-[90vh] w-[95%] max-w-lg -translate-x-1/2 -translate-y-1/2 overflow-auto rounded-xl bg-white p-6 text-slate-900 shadow-xl dark:bg-slate-900 dark:text-white"><Dialog.Title className="text-xl font-bold">{document ? "Upload New Version" : "Upload New Document"}</Dialog.Title><Dialog.Description className="my-2 text-sm">Unggahan versi akan dikirim untuk review.</Dialog.Description><form className="space-y-3" onSubmit={submit}>{!created && <><label className="block">Judul<input required name="title" maxLength={255} className="w-full rounded border bg-transparent p-2"/></label><label className="block">Kategori<select name="category" className="w-full rounded border bg-transparent p-2"><option value="SOP">SOP</option><option value="WI">Work Instruction</option><option value="POLICY">Policy</option><option value="ISO">Manual ISO</option></select></label><label className="block">Kode departemen<input name="dept_code" required pattern="[A-Za-z0-9]{1,16}" className="w-full rounded border bg-transparent p-2"/></label></>}<label className="block">Berkas (maks. 25 MiB)<input type="file" name="file" required className="block w-full"/></label><label className="block">Jenis revisi<select name="revision" className="w-full rounded border bg-transparent p-2"><option value="minor">Minor</option><option value="major">Major</option></select></label><label className="block">Catatan perubahan<textarea name="change_log" maxLength={2000} className="w-full rounded border bg-transparent p-2"/></label>{error && <p role="alert" className="text-red-600">{error}</p>}<button disabled={busy} className="rounded bg-blue-700 px-4 py-2 text-white">{busy ? "Menyimpan…" : "Unggah"}</button> <Dialog.Close type="button" disabled={busy}>Batal</Dialog.Close></form></Dialog.Content></Dialog.Portal></Dialog.Root>;
}

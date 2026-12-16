"use client";
import { useEffect, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { apiClient } from "@/lib/api-client";
import { PdfDocViewer } from "./PdfDocViewer";
import type { Document, History } from "./types";

export function DocumentDetailModal({ document, mode, company, close, saved }: { document: Document; mode: string; company: string; close: () => void; saved: () => void }) {
  const [history, setHistory] = useState<History[]>([]);
  const [error, setError] = useState("");
  const [comments, setComments] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const abort = new AbortController();
    void (async () => {
      try {
        const all: History[] = [];
        for (let page = 1; ; page++) {
          const rows = await apiClient<History[]>(`dms/documents/${document.doc_id}/history?page=${page}&page_size=100`, { signal: abort.signal });
          all.push(...rows);
          if (rows.length < 100) break;
        }
        if (!abort.signal.aborted) setHistory(all);
      } catch { if (!abort.signal.aborted) setError("Riwayat dokumen tidak tersedia."); }
    })();
    return () => abort.abort();
  }, [document.doc_id]);
  async function decide(decision: string) {
    setBusy(true); setError("");
    try {
      await apiClient(`dms/documents/${document.doc_id}/approve`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ version_id: document.current_version_id, decision, comments }) });
      saved(); close();
    } catch { setError("Keputusan gagal disimpan. Periksa status dan izin Anda."); saved(); }
    finally { setBusy(false); }
  }
  return <Dialog.Root open onOpenChange={open => !open && !busy && close()}><Dialog.Portal><Dialog.Overlay className="fixed inset-0 z-40 bg-black/50"/><Dialog.Content className="fixed left-1/2 top-1/2 z-50 max-h-[90vh] w-[95%] max-w-4xl -translate-x-1/2 -translate-y-1/2 overflow-auto rounded-xl bg-white p-6 text-slate-900 shadow-xl dark:bg-slate-900 dark:text-white"><Dialog.Title className="text-xl font-bold">{document.title}</Dialog.Title><Dialog.Description className="mb-5 text-sm">{document.doc_number} · {document.status.replaceAll("_", " ")}</Dialog.Description>{mode === "preview" && (document.current_version_id ? <PdfDocViewer url={`/api/proxy/dms/documents/${document.doc_id}/download`} company={company}/> : <p>Dokumen belum memiliki versi.</p>)}{mode === "history" && <div className="space-y-4">{history.length === 0 && <p>Belum ada riwayat versi.</p>}{history.map(version => <div key={version.version_id} className="border-l-2 border-blue-500 pl-4"><strong>v{version.version_number} · {version.file_name}</strong><p className="text-sm">{new Date(version.created_at).toLocaleString("id-ID")}</p><p>{version.change_log || "Tidak ada catatan perubahan"}</p>{version.approval && <p className="mt-1 text-sm">{version.approval.status} · {new Date(version.approval.action_at).toLocaleString("id-ID")} · {version.approval.comments || "Tanpa komentar"}</p>}</div>)}</div>}{mode === "approve" && <div className="space-y-3"><p>Keputusan berlaku untuk versi aktif yang menunggu review.</p><label className="block">Komentar<textarea maxLength={2000} value={comments} onChange={e => setComments(e.target.value)} className="w-full rounded border bg-transparent p-2"/></label><div className="flex gap-2"><button disabled={busy || document.status !== "PENDING_REVIEW"} className="rounded bg-green-700 px-4 py-2 text-white disabled:opacity-50" onClick={() => void decide("APPROVED")}>Approve</button><button disabled={busy || document.status !== "PENDING_REVIEW"} className="rounded bg-red-700 px-4 py-2 text-white disabled:opacity-50" onClick={() => void decide("REJECTED")}>Reject</button></div></div>}{error && <p role="alert" className="text-red-600">{error}</p>}<Dialog.Close className="mt-5 rounded border px-4 py-2">Tutup</Dialog.Close></Dialog.Content></Dialog.Portal></Dialog.Root>;
}

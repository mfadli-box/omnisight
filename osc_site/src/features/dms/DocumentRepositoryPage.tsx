"use client";
import { useCallback, useEffect, useState } from "react";
import { FileText, CheckCircle2, Archive, Clock, Upload } from "lucide-react";
import { apiClient } from "@/lib/api-client";
import { useCompanyStore } from "@/store/useCompanyStore";
import { DocumentTable } from "@/features/dms/DocumentTable";
import { DocumentDetailModal } from "@/features/dms/DocumentDetailModal";
import { UploadDocumentDialog } from "@/features/dms/UploadDocumentDialog";
import { categories, type Document, type History } from "@/features/dms/types";

export default function RepositoryPage() {
  const companyId = useCompanyStore(s => s.currentCompanyId);
  return <RepositoryContent key={companyId ?? "none"}/>;
}

function RepositoryContent() {
  const companyId = useCompanyStore(s => s.currentCompanyId);
  const companies = useCompanyStore(s => s.companies);
  const company = companies.find(c => c.id === companyId)?.name ?? "Perusahaan";
  const [documents, setDocuments] = useState<Document[]>([]);
  const [versions, setVersions] = useState<Record<string, History>>({});
  const [owners, setOwners] = useState<Record<string, string>>({});
  const [category, setCategory] = useState("");
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [dialog, setDialog] = useState<{ mode: string; doc: Document | null } | null>(null);
  const load = useCallback(async (signal?: AbortSignal) => {
    if (!companyId) return;
    setLoading(true);
    try {
      const all: Document[] = [];
      for (let page = 1; ; page++) {
        const result = await apiClient<{ items: Document[]; total: number }>(`dms/documents?page=${page}&page_size=100`, { signal });
        all.push(...result.items);
        if (all.length >= result.total || !result.items.length) break;
      }
      const histories = await Promise.allSettled(all.filter(d => d.current_version_id).map(async d => {
        const rows = await apiClient<History[]>(`dms/documents/${d.doc_id}/history?page=1&page_size=1`, { signal });
        return [d.doc_id, rows[0]] as const;
      }));
      if (signal?.aborted) return;
      setDocuments(all);
      setVersions(Object.fromEntries(histories.flatMap(r => r.status === "fulfilled" && r.value[1] ? [r.value] : [])));
      setError(histories.some(r => r.status === "rejected") ? "Sebagian informasi versi tidak tersedia." : "");
      try {
        const result = await apiClient<{ items: { user_id: string; full_name: string }[] }>("users?page=1&page_size=100", { signal });
        if (!signal?.aborted) setOwners(Object.fromEntries(result.items.map(u => [u.user_id, u.full_name])));
      } catch { if (!signal?.aborted) setOwners({}); }
    } catch { if (!signal?.aborted) { setDocuments([]); setVersions({}); setError("Dokumen tidak tersedia. Periksa akses perusahaan."); } }
    finally { if (!signal?.aborted) setLoading(false); }
  }, [companyId]);
  useEffect(() => { const abort = new AbortController(); queueMicrotask(() => { if (!abort.signal.aborted) void load(abort.signal); }); return () => abort.abort(); }, [load]);
  function action(mode: string, doc: Document) {
    if (mode === "download") {
      void (async () => {
        try {
          const response = await fetch(`/api/proxy/dms/documents/${doc.doc_id}/download`);
          if (!response.ok) throw new Error();
          const url = URL.createObjectURL(await response.blob());
          const link = document.createElement("a"); link.href = url; link.download = versions[doc.doc_id]?.file_name ?? doc.doc_number; link.click(); URL.revokeObjectURL(url);
        } catch { setError("Unduhan gagal."); }
      })();
    } else setDialog({ mode, doc });
  }
  const selected = documents.filter(d => (!category || d.category === category) && (!status || d.status === status));
  return <main className="space-y-6"><div className="flex flex-wrap items-end justify-between gap-4"><div><p className="text-sm font-medium text-blue-600">DOCUMENT MANAGEMENT</p><h1 className="text-3xl font-bold">Repositori Dokumen</h1><p className="mt-1 text-slate-500">Kelola dokumen standar dan riwayat persetujuan perusahaan.</p></div><button onClick={() => setDialog({ mode: "upload", doc: null })} className="flex items-center gap-2 rounded-lg bg-blue-700 px-4 py-2.5 text-white"><Upload size={17}/> Upload New Document</button></div>{error && <p role="alert" className="rounded bg-red-50 p-3 text-red-700">{error}</p>}<div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">{[[FileText, "Total SOP / Policy", documents.filter(d => ["SOP", "POLICY"].includes(d.category)).length], [Clock, "Pending Review", documents.filter(d => d.status === "PENDING_REVIEW").length], [CheckCircle2, "Approved Documents", documents.filter(d => d.status === "APPROVED").length], [Archive, "Archived", documents.filter(d => d.status === "ARCHIVED").length]].map(([Icon, label, count]) => { const Glyph = Icon as typeof FileText; return <div key={String(label)} className="rounded-xl border p-5"><Glyph size={20} className="mb-3 text-blue-600"/><p className="text-sm text-slate-500">{String(label)}</p><strong className="text-2xl">{loading ? "…" : String(count)}</strong></div>; })}</div><section className="rounded-xl border p-4"><div className="mb-4 flex flex-wrap items-center justify-between gap-3"><div className="flex flex-wrap gap-2" role="tablist" aria-label="Kategori dokumen">{categories.map(([value, label]) => <button key={label} role="tab" aria-selected={category === value} onClick={() => setCategory(value)} className={`rounded-lg px-3 py-2 text-sm ${category === value ? "bg-blue-700 text-white" : "bg-slate-100 text-slate-700"}`}>{label}</button>)}</div><select aria-label="Filter status" value={status} onChange={e => setStatus(e.target.value)} className="rounded border bg-transparent p-2"><option value="">Semua status</option>{["DRAFT", "PENDING_REVIEW", "APPROVED", "REJECTED", "ARCHIVED"].map(s => <option key={s} value={s}>{s.replaceAll("_", " ")}</option>)}</select></div><DocumentTable documents={selected} versions={versions} owners={owners} action={action}/></section>{dialog?.mode === "upload" && <UploadDocumentDialog key={dialog.doc?.doc_id ?? "new"} document={dialog.doc} close={() => setDialog(null)} saved={() => void load()}/ >}{dialog && dialog.mode !== "upload" && dialog.doc && <DocumentDetailModal key={dialog.doc.doc_id + dialog.mode} document={dialog.doc} mode={dialog.mode} company={company} close={() => setDialog(null)} saved={() => void load()}/>}</main>;
}

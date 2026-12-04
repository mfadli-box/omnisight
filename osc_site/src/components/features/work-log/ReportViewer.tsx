"use client";

import { useEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { loadReport } from "@/services/work-log";
import type { Scope } from "@/validations/shell.schema";
import type { QueueRow } from "@/validations/work-log.schema";

export default function ReportViewer({ row, scope, close }: { row: QueueRow; scope: Scope | null; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [markdown, setMarkdown] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [source, setSource] = useState(false);
  useEffect(() => { dialog.current?.showModal(); }, []);
  useEffect(() => {
    const controller = new AbortController();
    loadReport(scope, row.log_id, controller.signal).then(text => {
      if (!controller.signal.aborted) setMarkdown(text);
    }).catch(() => { if (!controller.signal.aborted) setError("Dokumen gagal dimuat. Tutup dan buka kembali untuk mencoba lagi."); });
    return () => controller.abort();
  }, [scope, row.log_id]);
  return <dialog ref={dialog} onClose={close} aria-labelledby="report-title"
    className="max-h-[88dvh] w-[min(54rem,94vw)] overflow-auto rounded-xl p-5 backdrop:bg-slate-900/50">
    <header className="flex items-start justify-between gap-4">
      <div><h2 id="report-title" className="section-title">{row.task_title}</h2><p className="text-sm text-slate-600">{row.doc_path}</p></div>
      <button onClick={() => dialog.current?.close()} className="underline">Tutup</button>
    </header>
    {error ? <p role="alert">{error}</p> : markdown === null ? <p role="status">Memuat dokumen…</p> :
      <><button className="my-4 rounded border px-3 py-2 text-sm" aria-pressed={source} onClick={() => setSource(!source)}>Sumber Markdown</button>
        {source ? <pre className="overflow-auto whitespace-pre-wrap">{markdown}</pre> :
          <article className="work-report"><Markdown remarkPlugins={[remarkGfm]} skipHtml
            components={{ img: ({ alt }) => <span>{alt}</span>, a: ({ href, children }) =>
              href && /^https?:\/\//i.test(href) ? <a href={href} target="_blank" rel="noopener noreferrer">{children}</a> : <span>{children}</span> }}>
            {markdown}
          </Markdown></article>}</>}
  </dialog>;
}

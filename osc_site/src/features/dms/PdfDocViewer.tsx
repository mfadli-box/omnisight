"use client";
import { useEffect, useRef, useState } from "react";
import type { PDFDocumentProxy } from "pdfjs-dist";

export function PdfDocViewer({ url, company }: { url: string; company: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const container = useRef<HTMLDivElement>(null);
  const [pdf, setPdf] = useState<PDFDocumentProxy | null>(null);
  const [page, setPage] = useState(1);
  const [zoom, setZoom] = useState(1);
  const [width, setWidth] = useState(600);
  const [error, setError] = useState("");
  useEffect(() => {
    let cancelled = false;
    let task: { destroy: () => Promise<void> } | undefined;
    void (async () => {
      try {
        const pdfjs = await import("pdfjs-dist");
        pdfjs.GlobalWorkerOptions.workerSrc = new URL("pdfjs-dist/build/pdf.worker.min.mjs", import.meta.url).toString();
        const response = await fetch(url, { cache: "no-store" });
        if (!response.ok) throw new Error("download");
        const content = response.headers.get("content-type") ?? "";
        if (!content.includes("pdf")) throw new Error("format");
        const loading = pdfjs.getDocument({ data: await response.arrayBuffer() });
        task = loading;
        const loaded = await loading.promise;
        if (!cancelled) setPdf(loaded);
      } catch { if (!cancelled) setError("Pratinjau tersedia untuk PDF. Unduh berkas Office untuk membukanya."); }
    })();
    return () => { cancelled = true; void task?.destroy(); };
  }, [url]);
  useEffect(() => {
    const element = container.current;
    if (!element) return;
    const observer = new ResizeObserver(() => setWidth(Math.max(200, element.clientWidth - 32)));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    if (!pdf || !canvas.current) return;
    let cancelled = false;
    let render: { cancel: () => void; promise: Promise<void> } | undefined;
    void (async () => {
      const pdfPage = await pdf.getPage(page);
      if (cancelled || !canvas.current) return;
      const base = pdfPage.getViewport({ scale: 1 });
      const viewport = pdfPage.getViewport({ scale: width / base.width * zoom });
      const canvasElement = canvas.current;
      const context = canvasElement.getContext("2d");
      if (!context) return;
      canvasElement.width = viewport.width;
      canvasElement.height = viewport.height;
      render = pdfPage.render({ canvas: canvasElement, canvasContext: context, viewport });
      await render.promise.catch(() => {});
    })();
    return () => { cancelled = true; render?.cancel(); };
  }, [pdf, page, zoom, width]);
  return <div ref={container}><div className="mb-3 flex flex-wrap items-center gap-2"><button onClick={() => setPage(p => Math.max(1, p - 1))} disabled={page <= 1}>←</button><span>{page} / {pdf?.numPages ?? "—"}</span><button onClick={() => setPage(p => Math.min(pdf?.numPages ?? 1, p + 1))} disabled={!pdf || page >= pdf.numPages}>→</button><button onClick={() => setZoom(z => Math.max(.5, z - .25))}>−</button><span>{Math.round(zoom * 100)}%</span><button onClick={() => setZoom(z => Math.min(3, z + .25))}>+</button><button onClick={() => setZoom(1)}>Fit to width</button></div>{error && <p role="alert">{error}</p>}<div className="overflow-auto"><div className="relative mx-auto w-fit"><canvas ref={canvas} className="max-w-none" />{pdf && <div aria-hidden className="pointer-events-none absolute inset-0 flex items-center justify-center overflow-hidden"><span className="-rotate-45 whitespace-nowrap text-2xl font-bold tracking-widest text-slate-500/30">CONFIDENTIAL - {company}</span></div>}</div></div></div>;
}

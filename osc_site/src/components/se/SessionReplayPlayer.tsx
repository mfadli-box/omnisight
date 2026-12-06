"use client";

import { useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { readPamRecording } from "@/services/pam";
import type { PamFrame, PamSession } from "@/validations/pam.schema";

const frameLabels = {
  start: "Rekaman dimulai", in: "Input operator disembunyikan", out: "Keluaran terminal",
  err: "Keluaran galat", end: "Rekaman selesai", interrupted: "Rekaman terputus",
};

export default function SessionReplayPlayer({ company, session, onClose }: {
  company: string; session: PamSession; onClose: () => void;
}) {
  const modal = useRef<HTMLDialogElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const terminal = useRef<Terminal | null>(null);
  const request = useRef<AbortController | null>(null);
  const cursor = useRef<{ after: number | null; frames: PamFrame[]; complete: boolean | null }>({
    after: null, frames: [], complete: null,
  });
  const playing = useRef(false);
  const working = useRef(false);
  const [active, setActive] = useState(false);
  const [events, setEvents] = useState<Array<Pick<PamFrame, "sequence" | "kind">>>([]);
  const [status, setStatus] = useState("");

  useEffect(() => {
    const dialog = modal.current;
    const element = viewport.current;
    if (!dialog || !element) return;
    dialog.showModal();
    const controller = new AbortController();
    request.current = controller;
    const tty = new Terminal({ disableStdin: true, scrollback: 1500, convertEol: false, cursorBlink: false });
    // Abaikan clipboard dan hyperlink yang berasal dari rekaman terminal.
    const clipboard = tty.parser.registerOscHandler(52, () => true);
    const links = tty.parser.registerOscHandler(8, () => true);
    const fit = new FitAddon();
    tty.loadAddon(fit);
    tty.open(element);
    fit.fit();
    const observer = new ResizeObserver(() => fit.fit());
    observer.observe(element);
    terminal.current = tty;
    return () => {
      controller.abort();
      playing.current = false;
      observer.disconnect();
      clipboard.dispose();
      links.dispose();
      terminal.current = null;
      tty.dispose();
      dialog.close();
    };
  }, []);

  async function play() {
    const controller = request.current;
    if (!controller || working.current) return;
    working.current = true;
    playing.current = true;
    setActive(true);
    setStatus("Memutar rekaman…");
    try {
      const position = cursor.current;
      while (playing.current && !controller.signal.aborted) {
        if (!position.frames.length && position.complete === null) {
          const page = await readPamRecording(company, session.id, position.after, controller.signal);
          if (controller.signal.aborted) break;
          position.frames = page.frames;
          position.after = page.next_after;
          if (page.next_after === null) position.complete = page.complete;
        }
        if (!playing.current || controller.signal.aborted) break;
        const frame = position.frames.shift();
        if (!frame) {
          setStatus(position.complete ? "Pemutaran selesai." : "Rekaman berakhir tanpa penanda selesai.");
          break;
        }
        if (frame.data) {
          const bytes = Uint8Array.from(atob(frame.data), char => char.charCodeAt(0));
          terminal.current?.write(bytes);
        }
        const { sequence, kind } = frame;
        setEvents(previous => [...previous.slice(-63), { sequence, kind }]);
        // Format penyimpanan menyediakan urutan frame tanpa waktu jeda asli.
        await new Promise(resolve => setTimeout(resolve, 60));
      }
    } catch (error) {
      if (!controller.signal.aborted) setStatus(error instanceof Error ? error.message : "Rekaman gagal diputar.");
    } finally {
      playing.current = false;
      working.current = false;
      if (!controller.signal.aborted) setActive(false);
    }
  }

  function reset() {
    if (working.current) return;
    terminal.current?.reset();
    cursor.current = { after: null, frames: [], complete: null };
    setEvents([]);
    setStatus("Rekaman siap diputar dari awal.");
  }

  return <dialog ref={modal} aria-labelledby="replay-title" onCancel={onClose}
    className="max-h-[90dvh] w-[95vw] max-w-4xl overflow-y-auto rounded-xl p-4 backdrop:bg-black/50">
    <header className="mb-3 flex items-start justify-between gap-2">
      <h2 id="replay-title" className="section-title min-w-0 break-words">Rekaman · {session.title}</h2>
      <button type="button" className="min-h-10 rounded border px-3 text-sm" onClick={onClose}>Tutup</button>
    </header>
    <div ref={viewport} className="h-[40dvh] min-w-0 overflow-hidden rounded bg-black p-2" />
    <div className="mt-3 flex flex-wrap gap-2 text-sm">
      <button type="button" disabled={active} className="min-h-10 rounded border px-3 disabled:opacity-50"
        onClick={() => void play()}>Putar</button>
      <button type="button" disabled={!active} className="min-h-10 rounded border px-3 disabled:opacity-50"
        onClick={() => { playing.current = false; setStatus("Pemutaran dijeda."); }}>Jeda</button>
      <button type="button" disabled={active} className="min-h-10 rounded border px-3 disabled:opacity-50"
        onClick={reset}>Dari awal</button>
    </div>
    <p role="status" className="mt-2 text-sm">{status}</p>
    {events.length > 0 && <section className="mt-3">
      <h3 className="font-medium">Audit frame terakhir</h3>
      <ol className="mt-1 max-h-28 overflow-y-auto text-sm" aria-label="Audit frame">
        {events.map(({ sequence, kind }) => <li key={sequence}>{sequence + 1}. {frameLabels[kind]}</li>)}
      </ol>
    </section>}
  </dialog>;
}

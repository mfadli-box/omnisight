"use client";

import { useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";

type Props = { containerId: string; name: string; mode: "exec" | "logs"; onClose: () => void };

export default function ContainerTerminalModal({ containerId, name, mode, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState("Menghubungkan…");
  useEffect(() => {
    const modal = dialog.current!;
    const element = viewport.current!;
    modal.showModal();
    const tty = new Terminal({ disableStdin: mode === "logs", convertEol: mode === "logs", scrollback: 2000 });
    const fit = new FitAddon();
    tty.loadAddon(fit);
    tty.open(element);
    fit.fit();
    const observer = new ResizeObserver(() => fit.fit());
    observer.observe(element);
    const url = new URL("/ws/v1/containers/" + containerId + "/" + mode, location.origin);
    url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(url);
    socket.binaryType = "arraybuffer";
    const resize = () => {
      if (mode === "exec" && socket.readyState === WebSocket.OPEN) {
        socket.send(new TextEncoder().encode(JSON.stringify({ cols: tty.cols, rows: tty.rows })));
      }
    };
    const size = tty.onResize(resize);
    socket.onopen = () => { setStatus("Terhubung"); resize(); if (mode === "exec") tty.focus(); };
    socket.onmessage = ({ data }) => tty.write(typeof data === "string" ? data : new Uint8Array(data));
    socket.onerror = () => setStatus("Koneksi gagal.");
    socket.onclose = event => setStatus(event.wasClean ? "Koneksi ditutup." : "Koneksi terputus.");
    const input = mode === "exec" ? tty.onData(data => {
      if (socket.readyState === WebSocket.OPEN) socket.send(data);
    }) : undefined;
    return () => {
      socket.onopen = socket.onmessage = socket.onerror = socket.onclose = null;
      input?.dispose();
      size.dispose();
      socket.close();
      observer.disconnect();
      tty.dispose();
      modal.close();
    };
  }, [containerId, mode]);
  return <dialog ref={dialog} aria-labelledby="container-session" onCancel={onClose}
    className="w-[95vw] max-w-5xl rounded-xl p-4 backdrop:bg-black/50">
    <header className="mb-3 flex items-center justify-between gap-3">
      <h2 id="container-session" className="section-title">{mode === "exec" ? "Terminal" : "Log langsung"} · {name}</h2>
      <button className="rounded border px-3 py-2" onClick={onClose}>Tutup</button>
    </header>
    <div className="h-[55vh] bg-black p-2" ref={viewport} />
    <p role="status" className="mt-2 text-sm">{status}</p>
  </dialog>;
}

"use client";

import { useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";

type Props = { credentialId: string; title: string; onClose: () => void };

export default function BastionTerminalModal({ credentialId, title, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState("Menghubungkan…");
  useEffect(() => {
    const modal = dialog.current!;
    const element = viewport.current!;
    modal.showModal();
    const request = new AbortController();
    const tty = new Terminal({ disableStdin: true, scrollback: 2000 });
    const fit = new FitAddon();
    tty.loadAddon(fit);
    tty.open(element);
    fit.fit();
    const observer = new ResizeObserver(() => fit.fit());
    observer.observe(element);
    let socket: WebSocket | undefined;
    tty.onData(data => {
      if (socket?.readyState === WebSocket.OPEN) socket.send(data);
    });
    async function connect() {
      const response = await fetch("/api/proxy/pam/ssh/ticket/" + encodeURIComponent(credentialId), {
        method: "POST", cache: "no-store", redirect: "error", signal: request.signal,
      });
      if (request.signal.aborted) return;
      if (!response.ok) {
        setStatus(response.status === 403 ? "Anda tidak memiliki izin membuka terminal." : "Tiket sesi gagal diperoleh.");
        return;
      }
      const { ticket } = await response.json();
      if (request.signal.aborted) return;
      const url = new URL("/api/v1/pam/ssh/tunnel", location.origin);
      url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
      socket = new WebSocket(url, ["pam.ssh.v1", "ticket." + ticket]);
      socket.binaryType = "arraybuffer";
      socket.onopen = () => {
        setStatus("Terhubung");
        tty.options.disableStdin = false;
        tty.focus();
      };
      socket.onmessage = ({ data }) => tty.write(typeof data === "string" ? data : new Uint8Array(data));
      socket.onerror = () => setStatus("Koneksi gagal.");
      socket.onclose = event => {
        tty.options.disableStdin = true;
        setStatus(event.wasClean ? "Sesi ditutup." : "Koneksi terputus.");
      };
    }
    connect().catch(() => { if (!request.signal.aborted) setStatus("Koneksi gagal."); });
    return () => {
      request.abort();
      if (socket) {
        socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
        socket.close();
      }
      observer.disconnect();
      tty.dispose();
      modal.close();
    };
  }, [credentialId]);

  return <dialog ref={dialog} aria-labelledby="bastion-title" onCancel={onClose}
    className="w-[95vw] max-w-5xl rounded-xl p-4 backdrop:bg-black/50">
    <header className="mb-3 flex items-center justify-between gap-3">
      <h2 id="bastion-title" className="section-title">Terminal SSH · {title}</h2>
      <button className="field" onClick={onClose}>Tutup</button>
    </header>
    <div ref={viewport} className="h-[55vh] bg-black p-2" />
    <p role="status" className="mt-2 text-sm">{status}</p>
  </dialog>;
}

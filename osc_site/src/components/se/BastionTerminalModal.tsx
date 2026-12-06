"use client";

import { useEffect, useRef, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { downloadRdp } from "@/services/pam";

type Props = { credentialId: string; title: string; company: string; protocol: "SSH" | "RDP"; onClose: () => void };

export default function BastionTerminalModal({ credentialId, title, company, protocol, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const rdpRequest = useRef<AbortController | null>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState(protocol === "SSH" ? "Menghubungkan…" : "");
  const [downloading, setDownloading] = useState(false);
  useEffect(() => {
    const modal = dialog.current!;
    modal.showModal();
    if (protocol === "RDP") return () => { rdpRequest.current?.abort(); modal.close(); };
    const element = viewport.current!;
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
        method: "POST", headers: { "X-Company-ID": company }, cache: "no-store", redirect: "error", signal: request.signal,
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
  }, [company, credentialId, protocol]);

  async function launchRdp() {
    if (downloading) return;
    const request = new AbortController();
    rdpRequest.current = request;
    setDownloading(true);
    setStatus("");
    try {
      const blob = await downloadRdp(company, credentialId, request.signal);
      if (request.signal.aborted) return;
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = "omnisight.rdp";
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      setStatus("Buka berkas yang diunduh di klien Remote Desktop.");
    } catch (error) {
      if (!request.signal.aborted) setStatus(error instanceof Error ? error.message : "Unduhan gagal.");
    } finally {
      if (!request.signal.aborted) setDownloading(false);
    }
  }

  return <dialog ref={dialog} aria-labelledby="bastion-title" onCancel={onClose}
    className="w-[95vw] max-w-5xl rounded-xl p-4 backdrop:bg-black/50">
    <header className="mb-3 flex items-center justify-between gap-3">
      <h2 id="bastion-title" className="section-title">Terminal {protocol} · {title}</h2>
      <button className="min-h-10 shrink-0 rounded border px-3 text-sm" type="button" onClick={onClose}>Tutup</button>
    </header>
    {protocol === "SSH" ? <div ref={viewport} className="h-[55dvh] min-w-0 overflow-hidden bg-black p-2" /> :
      <div className="space-y-3">
        <p className="text-sm">Unduh berkas koneksi lalu masuk melalui aplikasi Remote Desktop pada perangkat ini.</p>
        <button type="button" className="primary sm:w-auto" onClick={() => void launchRdp()} disabled={downloading}>
          {downloading ? "Mengunduh…" : "Unduh koneksi RDP"}
        </button>
      </div>}
    <p role="status" className="mt-2 text-sm">{status}</p>
  </dialog>;
}

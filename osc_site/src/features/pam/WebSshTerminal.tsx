"use client";
import { useEffect, useRef } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
export function WebSshTerminal({ socket }: { socket: WebSocket }) {
 const target = useRef<HTMLDivElement>(null);
 useEffect(() => { if (!target.current) return; const terminal = new Terminal({ cursorBlink: true, convertEol: false, theme: { background: "#0b1220" } }); const fit = new FitAddon(); terminal.loadAddon(fit); terminal.open(target.current); fit.fit(); terminal.focus(); const resize = new ResizeObserver(() => fit.fit()); resize.observe(target.current); const input = terminal.onData(data => { if (socket.readyState === WebSocket.OPEN) socket.send(data); }); const message = (event: MessageEvent) => { if (typeof event.data === "string") terminal.write(event.data); else if (event.data instanceof ArrayBuffer) terminal.write(new Uint8Array(event.data)); }; socket.addEventListener("message", message); return () => { socket.removeEventListener("message", message); resize.disconnect(); input.dispose(); terminal.dispose(); }; }, [socket]);
 return <div ref={target} className="h-full min-h-[420px] w-full bg-[#0b1220] p-3" />;
}

"use client";

import dynamic from "next/dynamic";
import Link from "next/link";
import { notFound } from "next/navigation";
import { useEffect, useState } from "react";
import { useTenant } from "@/context/TenantContext";
import { readPamSessions } from "@/services/pam";
import type { PamSession } from "@/validations/pam.schema";

const Replay = dynamic(() => import("./SessionReplayPlayer"), {
  ssr: false, loading: () => <p role="status" className="panel">Memuat pemutar…</p>,
});
const dateTime = new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeStyle: "short" });

function SessionList({ rows, onReplay }: { rows: PamSession[]; onReplay?: (session: PamSession) => void }) {
  if (!rows.length) return <p className="text-sm text-slate-600">{onReplay ? "Belum ada riwayat sesi." : "Tidak ada sesi aktif."}</p>;
  return <ul className="divide-y">{rows.map(row => <li key={row.id} className="flex flex-wrap items-center justify-between gap-2 py-3">
    <div className="min-w-0 break-words">
      <p className="font-medium">{row.title}</p>
      <p className="text-sm text-slate-600">{row.protocol} · {row.operator}</p>
      <p className="text-sm text-slate-600">
        <time dateTime={row.started_at}>{dateTime.format(new Date(row.started_at))}</time>
        {row.ended_at && <> — <time dateTime={row.ended_at}>{dateTime.format(new Date(row.ended_at))}</time></>}
        {!row.active && !row.ended_at && " · Status akhir tidak tercatat"}
      </p>
    </div>
    {row.replay_available && onReplay && <button type="button" className="min-h-10 rounded-lg border px-3 text-sm hover:bg-slate-50"
      aria-label={"Putar rekaman " + row.title} onClick={() => onReplay(row)}>Putar rekaman</button>}
  </li>)}</ul>;
}

export function BastionSessions() {
  const { data, busy } = useTenant();
  const company = data?.scope.company_id;
  const canRead = data?.profile.permissions.some(permission => permission.sub_module_code === "SE01" && permission.can_read);
  const [rows, setRows] = useState<PamSession[]>();
  const [selected, select] = useState<PamSession | null>(null);
  const [retry, refresh] = useState(0);
  const [error, setError] = useState("");

  useEffect(() => {
    if (!company || !canRead) return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    const companyId = company;
    async function update() {
      try {
        const sessions = await readPamSessions(companyId, controller.signal);
        if (!controller.signal.aborted) {
          setRows(sessions);
          setError("");
        }
      } catch (cause) {
        if (!controller.signal.aborted) setError(cause instanceof Error ? cause.message : "Daftar sesi gagal dimuat.");
      } finally {
        if (!controller.signal.aborted) timer = setTimeout(() => void update(), 15000);
      }
    }
    void update();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [company, canRead, retry]);

  if (busy) return <p className="p-4" role="status">Memuat akses PAM…</p>;
  if (!company || !canRead) notFound();

  return <main className="mx-auto max-w-6xl space-y-4 p-4 sm:p-6">
    <header className="flex flex-wrap items-center justify-between gap-3">
      <h1 className="text-2xl font-semibold">Terminal Bastion</h1>
      <Link className="font-medium text-teal-800 underline" href="/se/pam-vault">Buka Vault PAM</Link>
    </header>
    {error && <p role="alert" className="panel">{error}{" "}
      <button type="button" className="underline" onClick={() => refresh(value => value + 1)}>Coba lagi</button></p>}
    {!error && !rows && <p role="status" className="panel">Memuat sesi Bastion…</p>}
    {rows && <>
      <section className="panel space-y-2">
        <h2 className="section-title">Sesi aktif</h2>
        <SessionList rows={rows.filter(row => row.active)} />
      </section>
      <section className="panel space-y-2">
        <h2 className="section-title">Riwayat dan rekaman sesi</h2>
        <SessionList rows={rows.filter(row => !row.active)} onReplay={select} />
      </section>
    </>}
    {selected && <Replay key={selected.id} company={company} session={selected} onClose={() => select(null)} />}
  </main>;
}

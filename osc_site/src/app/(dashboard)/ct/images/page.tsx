"use client";

import dynamic from "next/dynamic";
import { notFound } from "next/navigation";
import { useEffect, useState } from "react";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { useTenant } from "@/context/TenantContext";
import { pruneImages, readHosts } from "@/services/container-images";
import type { Host } from "@/validations/container-images.schema";

const TerminalModal = dynamic(() => import("@/components/ct/ContainerTerminalModal"), { ssr: false });
const button = "min-h-11 rounded-md border px-3 font-medium disabled:opacity-50";
const bytes = new Intl.NumberFormat("id-ID", { style: "unit", unit: "byte" });
type Session = { containerId: string; name: string; mode: "exec" | "logs" };

function Inventory({ company, execute }: { company: string; execute: boolean }) {
  const [hosts, setHosts] = useState<Host[] | null>(null);
  const [selected, select] = useState("");
  const [session, setSession] = useState<Session | null>(null);
  const [revision, refresh] = useState(0);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [pending, setPending] = useState(false);
  const host = hosts?.find(item => item.host_id === selected);
  useEffect(() => {
    const controller = new AbortController();
    setError("");
    setHosts(null);
    readHosts(company, controller.signal).then(rows => {
      if (controller.signal.aborted) return;
      setHosts(rows);
      select(current => rows.some(row => row.host_id === current) ? current : rows[0]?.host_id ?? "");
    }).catch(cause => {
      if (!controller.signal.aborted) setError(cause instanceof Error ? cause.message : "Inventaris gagal dimuat.");
    });
    return () => controller.abort();
  }, [company, revision]);

  async function prune() {
    if (!host || pending || !execute || !window.confirm("Hapus semua image yang tidak digunakan container pada " + host.host_name + "?")) return;
    setPending(true);
    setMessage("");
    try {
      const reclaimed = await pruneImages(company, host.host_id);
      setMessage(host.host_name + " · Ruang dibebaskan " + bytes.format(reclaimed) + ".");
    } catch (cause) {
      setMessage(cause instanceof Error ? cause.message : "Hasil prune belum terkonfirmasi.");
    } finally {
      setPending(false);
      refresh(value => value + 1);
    }
  }
  const options = (hosts ?? []).map(row => ({ id: row.host_id, label: row.host_name }));
  return <>
    <section className="panel flex flex-wrap items-end gap-3">
      <div className="min-w-56 flex-1"><SearchableCombobox label="Host Docker" options={options}
        value={options.find(item => item.id === selected) ?? null} disabled={pending || !hosts?.length}
        onChange={option => { select(option?.id ?? ""); setMessage(""); setSession(null); }} /></div>
      <button className={button} disabled={pending} onClick={() => refresh(value => value + 1)}>Muat ulang</button>
    </section>
    {error ? <p role="alert">{error}</p> : !hosts ? <p role="status">Memuat inventaris…</p> :
      hosts.length === 0 && <p>Belum ada host Docker di perusahaan ini.</p>}
    {host && <>
      <section className="panel space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-3"><h2 className="section-title">Docker Image</h2>
          {execute && <button className={button} disabled={pending} onClick={() => void prune()}>Prune System Storage</button>}
        </div>
        {host.images.length ? <div className="overflow-x-auto"><table className="w-full text-left text-sm">
          <thead><tr>{["Repositori", "Tag", "Ukuran", "Dangling"].map(label => <th className="p-2" key={label}>{label}</th>)}</tr></thead>
          <tbody>{host.images.map((image, i) => <tr className="border-t" key={i}>
            <td className="p-2">{image.repository}</td><td>{image.tag}</td>
            <td>{bytes.format(image.size_bytes)}</td><td>{image.is_dangling ? "Ya" : "Tidak"}</td>
          </tr>)}</tbody></table></div> : <p>Belum ada image pada host ini.</p>}
      </section>
      <section className="panel space-y-3"><h2 className="section-title">Container</h2>
        {host.containers.length ? <ul>{host.containers.map(container => <li key={container.container_id}
          className="flex flex-wrap items-center gap-2 border-b py-2"><strong className="mr-auto">{container.name}</strong>
          {(["logs", "exec"] as const).filter(mode => mode === "logs" || execute).map(mode =>
            <button className={button} key={mode} onClick={() => setSession({ mode, name: container.name, containerId: container.container_id })}>
              {mode === "logs" ? "Log langsung" : "Terminal"}</button>)}
        </li>)}</ul> : <p>Belum ada container pada host ini.</p>}
      </section>
    </>}
    <p role="status">{pending ? "Prune sedang berjalan…" : message}</p>
    {session && <TerminalModal {...session} onClose={() => setSession(null)} />}
  </>;
}
export default function ImagesPage() {
  const { data, busy, error } = useTenant();
  if (busy) return <p role="status">Memuat perusahaan…</p>;
  if (!data) return <p role="alert">{error || "Perusahaan aktif tidak tersedia."}</p>;
  const permission = data.profile.permissions.find(row => row.sub_module_code === "CT02" && row.can_read);
  if (!permission) notFound();
  const company = data.companies.find(row => row.company_id === data.scope.company_id);
  return <main className="mx-auto max-w-6xl space-y-5 p-4 sm:p-6">
    <header><h1 className="text-2xl font-semibold">Image dan terminal container</h1><p>{company?.company_name}</p></header>
    <Inventory key={data.scope.company_id} company={data.scope.company_id} execute={!!permission.can_execute} />
  </main>;
}

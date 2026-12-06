"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { SearchableCombobox, type TenantOption } from "@/components/ui/searchable-combobox";
import { useTenant } from "@/context/TenantContext";
import { readAgentMetrics } from "@/services/agent-metrics";
import { listStores } from "@/services/hardware";
import { changeAllocation, listSubnets, readSubnet } from "@/services/ipam";
import { displayText } from "@/validations/hardware.schema";
import type { Allocation } from "@/validations/ipam.schema";
import type { Scope } from "@/validations/shell.schema";

const labels = { FREE: "Bebas", ALLOCATED: "Dialokasikan", DHCP_DYNAMIC: "DHCP dinamis",
  STALE: "Alokasi usang", RESERVED: "Dicadangkan", CONFLICT: "Konflik" };
function color(status: Allocation["status"]) {
  if (status === "FREE") return "bg-green-100 text-green-900 border-green-500";
  if (status === "RESERVED" || status === "CONFLICT") return "bg-red-100 text-red-900 border-red-500";
  return "bg-blue-100 text-blue-900 border-blue-500";
}

function useRead<T>(load: (signal: AbortSignal) => Promise<T>) {
  const [value, setValue] = useState<T>();
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    setValue(undefined);
    setError("");
    load(controller.signal).then(next => {
      if (!controller.signal.aborted) setValue(next);
    }).catch(cause => {
      if (!controller.signal.aborted) setError(cause instanceof Error ? cause.message : "Gagal memuat data.");
    });
    return () => controller.abort();
  }, [load, revision]);
  return { value, error, retry: () => setRevision(n => n + 1) };
}

type Access = { can_create: boolean; can_update: boolean };
type GridProps = { scope: Scope; id: string; access: Access; store: TenantOption | null;
  stores: TenantOption[]; servers: Map<string, string> };

function SubnetGrid({ scope, id, access, store, stores, servers }: GridProps) {
  const subnet = useRead(useCallback((signal: AbortSignal) => readSubnet(scope, id, signal), [scope, id]));
  const [selected, setSelected] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [message, setMessage] = useState("");
  const dialog = useRef<HTMLDialogElement>(null);
  async function change(status: "ALLOCATED" | "RESERVED" | "FREE") {
    if (!selected || saving) return;
    setSaving(true);
    try {
      await changeAllocation(scope, id, selected, status);
      setMessage("Perubahan alokasi " + selected + " tersimpan.");
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Perubahan gagal.");
    } finally {
      dialog.current?.close();
      setSaving(false);
      subnet.retry();
    }
  }

  if (subnet.error) return <p role="alert">{subnet.error} <button onClick={subnet.retry} className="underline">Coba lagi</button></p>;
  if (!subnet.value) return <p role="status">Memuat alokasi…</p>;
  const { cidr_prefix, gateway_ip, allocations, observations } = subnet.value;
  const prefix = cidr_prefix.slice(0, -4);
  const rows = new Map(allocations.map(row => [row.ip_address, row]));
  function describe(ip: string) {
    const row = rows.get(ip);
    const special = ip === prefix + "0" ? "Alamat jaringan" : ip === prefix + "255" ? "Broadcast" : ip === gateway_ip ? "Gateway" : "";
    const status = row?.status === "CONFLICT" ? "CONFLICT" : special ? "RESERVED" : row?.status ?? "FREE";
    return { row, special, status } as const;
  }
  const detail = selected ? describe(selected) : null;
  const assignment = detail?.status === "FREE" ? undefined : detail?.row;
  return <section className="panel space-y-4">
    <h2 className="section-title">{cidr_prefix}</h2>
    <div className="flex flex-wrap gap-2 text-sm">{(["FREE", "ALLOCATED", "RESERVED"] as const).map(status =>
      <span key={status} className={'rounded border px-2 py-1 ' + color(status)}>
        {labels[status]}{status === "RESERVED" && " / Konflik"}</span>)}</div>
    {store && <p>Alamat yang ditetapkan ke {store.label} ditandai dengan ✓.</p>}
    <div className="grid grid-cols-8 gap-1 md:grid-cols-[repeat(16,minmax(0,1fr))]">
      {Array.from({ length: 256 }, (_, octet) => {
        const ip = prefix + octet;
        const { row, status, special } = describe(ip);
        const matches = !store || (row?.store_id === store.id && status !== "FREE");
        const title = [ip, labels[status], special].filter(Boolean).join(" · ");
        return <button key={ip} disabled={!matches} aria-label={title} title={title}
          className={'rounded border py-2 text-xs tabular-nums focus-visible:outline-2 disabled:opacity-40 ' + color(status)}
          onClick={() => { setSelected(ip); dialog.current?.showModal(); }}>
          {store && matches && "✓ "}{octet}</button>;
      })}
    </div>
    <div>
      <h3 className="font-medium">Observasi Agent</h3>
      {observations.length ? <ul className="mt-2 max-h-52 divide-y overflow-auto text-sm">
        {observations.map((event, index) => <li key={index} className="flex flex-wrap justify-between gap-2 py-2">
          <span>{event.ip_address} · {event.mac_address}</span>
          <span>{event.reason === "MAC_MISMATCH" ? "MAC berbeda" : "IP belum dikenali"}</span>
          <time dateTime={event.observed_at}>{new Date(event.observed_at).toLocaleString("id-ID")}</time>
        </li>)}
      </ul> : <p className="text-sm text-slate-600">Belum ada observasi untuk subnet ini.</p>}
    </div>
    <p role="status">{message}</p>
    <dialog ref={dialog} aria-labelledby="ipam-detail-title" onClose={() => setSelected(null)}
      className="w-[min(26rem,94vw)] rounded-lg p-5 shadow-lg backdrop:bg-black/50">
      <h3 className="section-title" id="ipam-detail-title">{selected}</h3>
      {detail && <dl className="my-4 grid grid-cols-2 gap-2 text-sm">
        <dt>Status</dt><dd>{labels[detail.status]} {detail.special && '· ' + detail.special}</dd>
        <dt>Alamat MAC</dt><dd>{assignment?.mac_address || "—"}</dd>
        <dt>Hostname perangkat</dt><dd className="break-all">{assignment?.device_hostname || "—"}</dd>
        <dt>Server</dt><dd>{assignment?.server_id ? servers.get(assignment.server_id) || "Server ditetapkan (nama tidak tersedia)" : "—"}</dd>
        <dt>Toko</dt><dd>{assignment?.store_id ? stores.find(s => s.id === assignment.store_id)?.label || "Toko ditetapkan (nama tidak tersedia)" : "—"}</dd>
      </dl>}
      <div className="flex flex-wrap gap-3">
        <button autoFocus onClick={() => dialog.current?.close()} disabled={saving}>Tutup</button>
        {!detail?.special && detail?.status === "FREE" && access.can_create && <>
          <button disabled={saving} onClick={() => change("ALLOCATED")}>Alokasikan IP</button>
          <button disabled={saving} onClick={() => change("RESERVED")}>Cadangkan IP</button>
        </>}
        {!detail?.special && detail?.row && detail.status !== "FREE" && access.can_update &&
          <button disabled={saving} onClick={() => change("FREE")}>Bebaskan IP</button>}
      </div>
    </dialog>
  </section>;
}

function AreaSubnets({ scope, access }: { scope: Scope; access: Access }) {
  const subnets = useRead(useCallback((signal: AbortSignal) => listSubnets(scope, signal), [scope]));
  const stores = useRead(useCallback((signal: AbortSignal) => listStores(scope, signal), [scope]));
  const servers = useRead(useCallback(async (signal: AbortSignal) => new Map(
    (await readAgentMetrics(scope.company_id, signal)).map(s => [s.server_id, displayText.parse(s.host)])), [scope]));
  const [store, setStore] = useState<TenantOption | null>(null);
  const [choice, setChoice] = useState<TenantOption | null>(null);
  const subnet = choice ?? subnets.value?.[0] ?? null;
  if (subnets.error) return <p role="alert">{subnets.error} <button className="underline" onClick={subnets.retry}>Coba lagi</button></p>;
  if (!subnets.value) return <p role="status">Memuat subnet…</p>;
  if (!subnets.value.length) return <p role="status">Belum ada subnet IPv4 /24 yang tersedia untuk area ini.</p>;
  return <>
    <div className="panel grid gap-4 sm:grid-cols-2">
      <div><SearchableCombobox label="Subnet" options={subnets.value} value={subnet} onChange={setChoice} /></div>
      <div><SearchableCombobox label="Filter alokasi toko" options={stores.value ?? []} value={store}
        onChange={setStore} disabled={!stores.value?.length} />
        {store && <button onClick={() => setStore(null)} className="underline">Semua toko</button>}
        {stores.error && <button onClick={stores.retry} className="underline">Muat ulang daftar toko</button>}</div>
    </div>
    {subnet && <SubnetGrid key={subnet.id} scope={scope} id={subnet.id} access={access} store={store}
      stores={stores.value ?? []} servers={servers.value ?? new Map()} />}
  </>;
}

export function IpamDashboard() {
  const { data } = useTenant();
  const access = data?.profile.permissions.find(p => p.sub_module_code === "NP02");
  return <main className="space-y-5 p-4 sm:p-6">
    <h1 className="text-2xl font-semibold">Alokasi alamat IP</h1>
    {!data ? <p>Memuat konteks perusahaan…</p> : !access?.can_read ? <p role="alert">Anda tidak memiliki izin membaca IPAM.</p> :
      !data.scope.area_id ? <p>Pilih area di menu perusahaan untuk melihat subnet.</p> :
      <AreaSubnets key={data.scope.company_id + data.scope.area_id} scope={data.scope} access={access} />}
  </main>;
}

"use client";

import { SensorReadings } from "./SensorReadings";
import { useCallback, useEffect, useRef, useState } from "react";
import { SearchableCombobox, type TenantOption } from "@/components/ui/searchable-combobox";
import { useTenant } from "@/context/TenantContext";
import { listRacks, loadRack, moveDevice } from "@/services/dcim";
import type { Placement, RackMap } from "@/validations/dcim.schema";

function useResource<T>(read: (signal: AbortSignal) => Promise<T>) {
  const [data, setData] = useState<T>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    read(controller.signal).then(value => {
      if (!controller.signal.aborted) setData(value);
    }).catch(e => {
      if (!controller.signal.aborted) setError(e instanceof Error ? e.message : "Gagal memuat rak.");
    });
    return () => controller.abort();
  }, [read, attempt]);
  return { data, error, refresh() { setData(undefined); setError(""); setAttempt(v => v + 1); } };
}

function Pending({ error, refresh }: { error: string; refresh: () => void }) {
  return error ? <p role="alert">{error} <button className="underline" onClick={refresh}>Coba lagi</button></p> :
    <p role="status">Memuat data rak…</p>;
}

const number = new Intl.NumberFormat("id-ID", { maximumFractionDigits: 0 });
function RackMeters({ map }: { map: RackMap }) {
  const power = map.total_power_watts;
  const limit = map.max_power_watts;
  return <aside className="space-y-4">
    <section className="panel space-y-2">
      <h2 className="font-semibold">Daya perangkat</h2>
      <p><strong>{number.format(power)} W</strong> dari kapasitas {number.format(limit)} W</p>
      {limit > 0 && <meter className="w-full" aria-label="Pemakaian daya rak" min={0} max={limit} value={Math.min(power, limit)} />}
      {power > limit && <p role="alert">Daya melebihi kapasitas sebesar {number.format(power - limit)} W.</p>}
      {map.missing_power_count > 0 && <p>Daya {map.missing_power_count} perangkat belum tercatat. Total daya dan estimasi panas hanya mencakup perangkat dengan data daya.</p>}
    </section>
    <section className="panel space-y-2">
      <h2 className="font-semibold">Beban panas</h2>
      <p><strong>{number.format(power * 3.41214)} BTU/jam</strong></p>
      <p className="text-sm">Estimasi jika seluruh daya perangkat berubah menjadi panas di dalam rak.</p>
      <p className="text-sm">Suhu sensor (°C) belum tersedia.</p>
    </section>
  </aside>;
}

function RackDetail({ company, rack, canUpdate }: { company: string; rack: string; canUpdate: boolean }) {
  const read = useCallback((signal: AbortSignal) => loadRack(company, rack, signal), [company, rack]);
  const { data, error, refresh } = useResource(read);
  const [selected, setSelected] = useState<Placement | null>(null);
  const [target, setTarget] = useState("");
  const [notice, setNotice] = useState("");
  const [saving, setSaving] = useState(false);
  const busy = useRef(false);
  const drag = useRef<Placement | null>(null);
  function fits(p: Placement, start: number) {
    const end = start + p.u_height - 1;
    const slots = data?.slots.filter(s => s.unit >= start && s.unit <= end) ?? [];
    return slots.length === p.u_height && slots.every(s => !s.placement || s.placement.asset_id === p.asset_id);
  }
  function select(p: Placement) {
    setSelected(p);
    setTarget("");
    setNotice("");
  }
  async function move(p: Placement, start: number) {
    if (busy.current || !canUpdate || p.start_u_position === start) return;
    if (!fits(p, start)) {
      setNotice("Ruang tidak cukup atau slot tujuan sudah terisi.");
      return;
    }
    busy.current = true;
    setSaving(true);
    setNotice("");
    try {
      await moveDevice(company, rack, p, start);
      setNotice(p.asset_name + " dipindahkan ke U" + start + ".");
    } catch (e) {
      setNotice(e instanceof Error ? e.message : "Pemindahan gagal.");
    } finally {
      drag.current = null;
      setSelected(null);
      setSaving(false);
      busy.current = false;
      refresh();
    }
  }
  return <div className="space-y-3">
    <p role="status">{saving ? "Menyimpan posisi…" : notice}</p>
    {!data ? <Pending error={error} refresh={refresh} /> :
      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(16rem,1fr)]">
        <section className="panel space-y-3">
          <h2 className="font-semibold">Susunan rak · {data.slots.length}U</h2>
          {!data.slots.some(s => s.placement) ? <p>Rak ini kosong.</p> :
            canUpdate && <p className="text-sm">Seret perangkat ke unit awal tujuan, atau pilih perangkat lalu tentukan posisi barunya.</p>}
          {selected && <div className="flex flex-wrap items-end gap-3">
            <label className="label">Posisi baru untuk {selected.asset_name}
              <select className="field" value={target} disabled={saving} onChange={e => setTarget(e.target.value)}>
                <option value="">Pilih unit awal</option>
                {data.slots.filter(s => s.unit !== selected.start_u_position && fits(selected, s.unit)).map(s =>
                  <option key={s.unit} value={s.unit}>U{s.unit}</option>)}
              </select>
            </label>
            <button className="underline" disabled={!target || saving} onClick={() => move(selected, Number(target))}>Pindahkan</button>
          </div>}
          <ol className="overflow-hidden rounded-md border">
            {data.slots.map(({ unit, placement: p }) => {
              const editable = canUpdate && !saving && p && p.power_draw_watts !== null && p.weight_kg !== null;
              const top = p && unit === p.start_u_position + p.u_height - 1;
              const label = p && (p.asset_name + " · " + p.u_height + "U");
              return <li key={unit} className="flex min-h-7 items-stretch border-b last:border-0"
                onDragOver={e => { if (drag.current) e.preventDefault(); }}
                onDrop={e => {
                  e.preventDefault();
                  const device = drag.current;
                  drag.current = null;
                  if (device) void move(device, unit);
                }}>
                <span className="w-14 shrink-0 bg-slate-800 px-2 py-1 text-right font-mono text-xs text-white">U{unit}</span>
                {p ? <button type="button" disabled={!editable} draggable={!!editable}
                  aria-label={label + ", unit " + unit} aria-pressed={selected?.asset_id === p.asset_id}
                  tabIndex={top ? 0 : -1} title={editable ? label || "" : label + (canUpdate ? " · Data daya dan berat diperlukan" : "")}
                  className="min-w-0 flex-1 truncate bg-teal-100 px-3 text-left text-sm text-teal-950 enabled:cursor-grab aria-pressed:bg-teal-200"
                  onClick={() => select(p)} onDragEnd={() => { drag.current = null; }}
                  onDragStart={e => {
                    drag.current = p;
                    e.dataTransfer.effectAllowed = "move";
                    e.dataTransfer.setData("text/plain", "rack-device");
                  }}>{top ? label : <span aria-hidden="true">│</span>}</button> :
                  <span className="px-3 py-1 text-xs opacity-60">Kosong</span>}
              </li>;
            })}
          </ol>
        </section>
        <RackMeters map={data} />
      </div>}
  </div>;
}

function RackSelector({ company, canUpdate }: { company: string; canUpdate: boolean }) {
  const read = useCallback((signal: AbortSignal) => listRacks(company, signal), [company]);
  const { data, error, refresh } = useResource(read);
  const [choice, setChoice] = useState<TenantOption | null | undefined>();
  if (!data) return <Pending error={error} refresh={refresh} />;
  if (!data.length) return <p>Belum ada rak untuk perusahaan ini.</p>;
  const rack = choice === undefined ? data[0] : choice;
  return <>
    <div className="max-w-sm"><SearchableCombobox label="Rak pusat data" value={rack} options={data} onChange={setChoice} /></div>
    {rack && <RackDetail key={rack.id} rack={rack.id} company={company} canUpdate={canUpdate} />}
  </>;
}

export function RackVisualizer() {
  const { data } = useTenant();
  const access = data?.profile.permissions.find(p => p.sub_module_code === "AM02");
  return <main className="space-y-4 p-4 sm:p-6">
    <h1 className="text-2xl font-semibold">Peta rak DCIM</h1>
    {!data ? <p role="status">Memuat perusahaan…</p> : access?.can_read ?
      <>
        <RackSelector key={data.scope.company_id} company={data.scope.company_id} canUpdate={access.can_update} />
        <SensorReadings key={data.scope.company_id} company={data.scope.company_id} />
      </> :
      <p role="alert">Anda tidak memiliki izin untuk melihat rak.</p>}
  </main>;
}

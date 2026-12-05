"use client";

import { useEffect, useState } from "react";
import { SearchableCombobox, type TenantOption } from "@/components/ui/searchable-combobox";
import { useTenant } from "@/context/TenantContext";
import { loadStoreAssets } from "@/services/store-assets";
import type { Scope } from "@/validations/shell.schema";
import type { StoreAssets } from "@/validations/store-assets.schema";

function Equipment({ edc, digisign }: StoreAssets) {
  const cashiers = new Map<string, StoreAssets["edc"]>();
  for (const terminal of edc) {
    const slot = terminal.connect_target || "Belum ditetapkan";
    const group = cashiers.get(slot) ?? [];
    group.push(terminal);
    cashiers.set(slot, group);
  }
  return <>
    <section className="space-y-3">
      <h2 className="text-xl font-semibold">Terminal EDC</h2>
      {!edc.length && <p>Belum ada terminal EDC terdaftar.</p>}
      {Array.from(cashiers, ([slot, terminals]) => <div key={slot} className="space-y-2">
        <h3 className="font-medium">Kasir · {slot}</h3>
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {terminals.map(t => <article className="panel min-w-0 break-words" key={t.id}>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h4 className="font-semibold">{t.bank_name}</h4>
              <span className="rounded-full border px-2 text-sm">{t.is_active ? "Aktif" : "Nonaktif"}</span>
            </div>
            <p>{t.edc_model} · {t.connection_type}</p>
            <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-3 text-sm">
              <dt>MID</dt><dd>{t.mid_code}</dd><dt>TID</dt><dd>{t.tid_code}</dd>
            </dl>
          </article>)}
        </div>
      </div>)}
    </section>
    <section className="space-y-3">
      <h2 className="text-xl font-semibold">DigiSign dan TV Display</h2>
      {!digisign.length && <p>Belum ada pemutar DigiSign terdaftar.</p>}
      {digisign.map(p => <article key={p.id} className="panel space-y-2 break-words">
        <h3 className="font-semibold">Pemutar {p.pc_brand}</h3>
        <p>Nomor seri {p.pc_serial_number} · Status sewa {p.rental_status}</p>
        <h4 className="font-medium">TV terdaftar ({p.tv_unit_count})</h4>
        <ul className="divide-y">
          {[[p.tv1_brand, p.tv1_serial_number], [p.tv2_brand, p.tv2_serial_number]]
            .slice(0, p.tv_unit_count).map(([brand, serial], i) =>
              <li className="py-2" key={i}>TV {i + 1} · {brand || "Merek belum tercatat"} · {serial || "Nomor seri belum tercatat"}</li>)}
        </ul>
      </article>)}
    </section>
  </>;
}

function AreaInventory({ scope }: { scope: Scope }) {
  const [rows, setRows] = useState<StoreAssets[]>();
  const [selected, setSelected] = useState<TenantOption | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    loadStoreAssets(scope, controller.signal).then(result => {
      if (!controller.signal.aborted) setRows(result);
    }).catch((e: unknown) => {
      if (!controller.signal.aborted) setError(e instanceof Error && e.constructor === Error
        ? e.message : "Inventaris toko gagal dimuat.");
    });
    return () => controller.abort();
  }, [scope, attempt]);
  if (error) return <p role="alert">{error} <button className="underline" onClick={() => {
    setError(""); setAttempt(n => n + 1);
  }}>Coba lagi</button></p>;
  if (!rows) return <p role="status">Memuat inventaris toko…</p>;
  if (!rows.length) return <p>Tidak ada toko yang dapat diakses di area ini.</p>;
  const current = rows.find(row => row.store.id === selected?.id);
  return <>
    <div className="panel"><div className="max-w-sm">
      <SearchableCombobox label="Toko" value={selected} onChange={setSelected}
        options={rows.map(({ store }) => ({ id: store.id, label: store.name, sublabel: store.code }))} />
    </div></div>
    {current && <Equipment {...current} />}
  </>;
}

export function StoreAssetsDashboard() {
  const { data } = useTenant();
  if (!data) return null;
  const access = data.profile.permissions.find(p => p.sub_module_code === "AM03");
  return <main className="space-y-5 p-4 sm:p-6">
    <h1 className="text-2xl font-semibold">Inventaris perangkat toko</h1>
    {!access?.can_read ? <p role="alert">Anda tidak memiliki izin untuk melihat inventaris.</p> :
      !data.scope.area_id ? <p>Pilih area di menu perusahaan untuk melihat daftar toko.</p> :
      <AreaInventory key={data.scope.company_id + data.scope.area_id} scope={data.scope} />}
  </main>;
}

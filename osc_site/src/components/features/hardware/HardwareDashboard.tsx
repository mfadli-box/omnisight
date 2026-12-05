"use client";

import { useCallback, useEffect, useState } from "react";
import { SearchableCombobox, type TenantOption } from "@/components/ui/searchable-combobox";
import { useTenant } from "@/context/TenantContext";
import { listStores, loadInventory } from "@/services/hardware";
import type { Scope } from "@/validations/shell.schema";
import { AccountForm } from "./AccountForm";
import { InventoryTable } from "./InventoryTable";

function useLoad<T>(load: (signal: AbortSignal) => Promise<T>) {
  const [data, setData] = useState<T>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    setError("");
    setData(undefined);
    load(controller.signal).then(result => {
      if (!controller.signal.aborted) setData(result);
    }).catch(() => {
      if (!controller.signal.aborted) setError("Data gagal dimuat.");
    });
    return () => controller.abort();
  }, [load, attempt]);
  return { data, error, retry: () => setAttempt(value => value + 1) };
}

function Retry({ retry }: { retry: () => void }) {
  return <p role="alert">Data gagal dimuat. <button className="underline" onClick={retry}>Coba lagi</button></p>;
}

function StoreInventory({ scope, store }: { scope: Scope; store: string }) {
  const load = useCallback((signal: AbortSignal) => loadInventory(scope, store, signal), [scope, store]);
  const inventory = useLoad(load);
  if (inventory.error) return <Retry retry={inventory.retry} />;
  if (!inventory.data) return <p role="status">Memuat perangkat…</p>;
  return <InventoryTable inventory={inventory.data} />;
}

function StoreSelector({ scope, canCreate }: { scope: Scope; canCreate: boolean }) {
  const load = useCallback((signal: AbortSignal) => listStores(scope, signal), [scope]);
  const stores = useLoad(load);
  const [store, setStore] = useState<TenantOption | null>(null);
  if (stores.error) return <Retry retry={stores.retry} />;
  if (!stores.data) return <p role="status">Memuat daftar toko…</p>;
  if (!stores.data.length) return <p role="status">Tidak ada toko yang dapat diakses di area ini.</p>;
  return <>
    <div className="panel"><div className="max-w-sm">
      <SearchableCombobox label="Toko" options={stores.data} value={store} onChange={setStore} />
    </div></div>
    {store && <div className="space-y-5" key={store.id}>
      <StoreInventory scope={scope} store={store.id} />
      {canCreate && <AccountForm scope={scope} store={store.id} />}
    </div>}
  </>;
}

export function HardwareDashboard() {
  const { data } = useTenant();
  if (!data) return null;
  const access = data.profile.permissions.find(p => p.sub_module_code === "AM01");
  return <main className="space-y-5 p-4 sm:p-6">
    <h1 className="text-2xl font-semibold">Inventaris perangkat keras</h1>
    {!access?.can_read ? <p role="alert">Anda tidak memiliki izin untuk melihat inventaris.</p> :
      !data.scope.area_id ? <p>Pilih area di menu perusahaan untuk melihat daftar toko.</p> :
      <StoreSelector scope={data.scope} canCreate={access.can_create} />}
  </main>;
}

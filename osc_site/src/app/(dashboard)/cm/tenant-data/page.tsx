"use client";

import { useEffect, useState } from "react";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { useTenant } from "@/context/TenantContext";
import { tenantFetch } from "@/services/tenant";
import { permissionMatrixSchema } from "@/validations/permission.schema";
import type { z } from "zod";

const actions = [
  ["can_create", "Buat"], ["can_read", "Baca"], ["can_update", "Ubah"], ["can_delete", "Hapus"], ["can_execute", "Jalankan"],
] as const;
type Matrix = z.infer<typeof permissionMatrixSchema>;
type Module = Matrix[number]["modules"][number];

export default function TenantDataPage() {
  const { data } = useTenant();
  const scope = data?.scope ?? null;
  const [matrix, setMatrix] = useState<Matrix>();
  const [selection, setSelection] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const selected = matrix?.find(role => role.id === selection) ?? matrix?.[0];

  useEffect(() => {
    if (!scope) return;
    const request = new AbortController();
    tenantFetch("/api/proxy/cm/permissions", scope, { signal: request.signal })
      .then(async response => {
        if (!response.ok) throw new Error();
        setMatrix(permissionMatrixSchema.parse(await response.json()));
      }).catch(() => { if (!request.signal.aborted) setMessage("Matriks izin gagal dimuat."); });
    return () => request.abort();
  }, [scope]);

  async function update(module: Module, action: typeof actions[number][0]) {
    if (!selected?.editable || busy) return;
    const inputs = { can_create: module.can_create, can_read: module.can_read, can_update: module.can_update,
      can_delete: module.can_delete, can_execute: module.can_execute, [action]: !module[action] };
    setBusy(true);
    try {
      const response = await tenantFetch("/api/proxy/cm/permissions/" + selected.id + "/" + module.code, scope, {
        method: "PUT", headers: { "Content-Type": "application/json" }, body: JSON.stringify(inputs),
      });
      if (!response.ok) throw new Error();
      setMatrix(previous => previous?.map(role => role.id === selected.id ? {
        ...role, modules: role.modules.map(row => row.code === module.code ? { ...row, ...inputs } : row),
      } : role));
      setMessage("Izin disimpan.");
    } catch {
      setMessage("Izin gagal disimpan.");
    } finally {
      setBusy(false);
    }
  }

  return <main className="space-y-4 p-4 sm:p-6">
    <h1 className="text-2xl font-semibold">Akses perusahaan dan area</h1>
    <div className="panel">
      <h2 className="section-title">Matriks izin</h2>
      {selected && <div className="my-3 max-w-sm">
        <SearchableCombobox label="Peran" disabled={busy} value={{ id: selected.id, label: selected.name }}
          options={matrix?.map(role => ({ id: role.id, label: role.name })) ?? []}
          onChange={role => setSelection(role?.id ?? "")} />
      </div>}
      <p role="status" className="text-sm">{message || (!matrix ? "Memuat matriks izin…" : "")}</p>
      {selected && <div className="mt-3 overflow-x-auto">
        <table className="master-table min-w-[30rem]">
          <thead><tr><th scope="col">Modul</th>
            {actions.map(([key, label]) => <th scope="col" key={key}>{label}</th>)}</tr></thead>
          <tbody>{selected.modules.map(module => <tr key={module.code}>
            <th scope="row">{module.label}</th>
            {actions.map(([key, label]) => <td key={key}>
              <input type="checkbox" className="size-5 accent-teal-800" checked={module[key]}
                aria-label={label + " · " + module.label} disabled={busy || !selected.editable}
                onChange={() => void update(module, key)} />
            </td>)}
          </tr>)}</tbody>
        </table>
      </div>}
    </div>
  </main>;
}

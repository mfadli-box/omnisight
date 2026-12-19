"use client";

import { useEffect, useState } from "react";
import type { z } from "zod";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { TextField } from "@/components/ui/input";
import { SettingsDialog } from "@/features/settings/SettingsUi";
import { apiClient, ApiError } from "@/lib/api-client";
import type { Company } from "@/types/company";
import { areaAccessSchema, userError, type UserRecord } from "./schema";

type Props = {
  user: UserRecord;
  company: Company;
  editable: boolean;
  close: () => void;
  saved: () => void;
};

export function AreaAccessDialog({ user, company, editable, close, saved }: Props) {
  const path = `users/${user.user_id}/area-access`;
  const [areas, setAreas] = useState<z.infer<typeof areaAccessSchema>>();
  const [changed, setChanged] = useState<Set<string>>(new Set());
  const [search, setSearch] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    const request = new AbortController();
    apiClient<unknown>(path, { signal: request.signal, headers: { "X-Company-ID": company.id } })
      .then((data) => areaAccessSchema.parse(data))
      .then((data) => { if (!request.signal.aborted) setAreas(data); })
      .catch((failure) => { if (!request.signal.aborted) setError(userError(failure)); });
    return () => request.abort();
  }, [company.id, path]);

  const visible = areas?.filter(({ name, code }) =>
    `${code} ${name}`.toLowerCase().includes(search.trim().toLowerCase()));
  const modified = areas?.filter((area) => changed.has(area.id)) ?? [];
  const add = modified.filter((area) => !area.assigned);
  const remove = modified.filter((area) => area.assigned);
  const limitError = changed.size > 256 ? "Simpan maksimal 256 perubahan sekaligus." : "";

  async function save() {
    setBusy(true);
    setError("");
    try {
      await apiClient(path, {
        method: "PATCH", headers: { "Content-Type": "application/json", "X-Company-ID": company.id },
        body: JSON.stringify({ add: add.map((a) => a.id), remove: remove.map((a) => a.id) }),
      });
      saved();
    } catch (failure) {
      setError(failure instanceof ApiError && failure.status === 409
        ? "Penugasan sudah berubah. Tutup dan buka kembali Akses Area untuk memuat data terbaru."
        : userError(failure));
    } finally {
      setBusy(false);
    }
  }

  return <SettingsDialog title="Akses Area" description={`${user.full_name} · ${company.name}`} busy={busy} close={close}>
    <div className="grid gap-4">
      <p>Penugasan menentukan cakupan toko dan kelayakan penugasan tiket per lokasi. Area Utama tidak berubah.</p>
      {!areas && !error && <p role="status">Memuat area…</p>}
      {areas?.length === 0 && <p role="status">Tidak ada area yang dapat Anda delegasikan.</p>}
      {!!areas?.length && <>
        <TextField label="Cari Area" type="search" value={search} placeholder="Kode atau nama area"
          onChange={(event) => setSearch(event.target.value)} />
        <fieldset className="grid max-h-60 gap-2 overflow-y-auto" aria-describedby="area-help">
          <legend className="mb-2 font-semibold">Area Dalam Cakupan Anda</legend>
          {visible?.length === 0 && <p>Tidak ada area yang cocok.</p>}
          {visible?.map((area) => <Field key={area.id} className="flex items-center gap-3 rounded-lg border p-3">
            <Checkbox id={area.id} checked={area.assigned !== changed.has(area.id)}
              disabled={busy || !editable} aria-invalid={!!limitError}
              aria-describedby={limitError ? "area-limit" : "area-help"}
              onCheckedChange={() => setChanged((previous) => {
                const next = new Set(previous);
                if (next.has(area.id)) next.delete(area.id);
                else next.add(area.id);
                return next;
              })} />
            <FieldLabel className="normal-case flex-1 break-words" htmlFor={area.id}>
              {area.code} · {area.name}{!area.active && " (nonaktif, hanya dapat dicabut)"}
              {area.all_stores && <span className="block font-semibold">Semua Store Perusahaan</span>}
            </FieldLabel>
          </Field>)}
        </fieldset>
        <p id="area-help" className="text-sm">SA, CA, dan pengguna dengan akses HO aktif dapat mengelola semua toko sesuai izin AM05. Akses di luar daftar tidak berubah.</p>
        <FieldError id="area-limit">{limitError}</FieldError>
        {editable && <div role="status" className="grid gap-1 text-sm">
          {!!add.length && <p>Tambah akses ke {add.map((a) => a.code).join(", ")}.</p>}
          {!!remove.length && <p>Cabut akses ke {remove.map((a) => a.code).join(", ")}.</p>}
        </div>}
      </>}
      <FieldError>{error}</FieldError>
      <div className="flex flex-wrap justify-end gap-2">
        <Button variant="outline" disabled={busy} onClick={close}>Tutup</Button>
        {editable && <Button onClick={save} disabled={busy || !changed.size || !!limitError}>
          {busy ? "Menyimpan…" : "Simpan Akses"}
        </Button>}
      </div>
    </div>
  </SettingsDialog>;
}

"use client";

import { CellText } from "@/components/ui/data-table/CellText";
import { Button } from "@/components/ui/button";
import { Checkbox as StudioCheckbox } from "@/components/ui/checkbox";
import { useEffect, useState } from "react";
import { ChevronRight, LoaderCircle, Save } from "lucide-react";
import { apiClient } from "@/lib/api-client";
import { TableFrame } from "@/components/ui/data-table/TableFrame";
import { permissionListSchema, roleError, type Permission, type Role, type RoleOptions } from "@/features/roles/schema";
import type { Company } from "@/types/company";
import { RoleDialog } from "./RoleFormDialog";
import styles from "./roles.module.css";

const actions = [
  ["can_view", "View", 1],
  ["can_create", "Create", 2],
  ["can_update", "Update", 4],
  ["can_delete", "Delete", 8],
  ["can_export", "Export", 16],
] as const;
const allActions = 31;
const maxRows = 64;
type Checks = Map<string, number>;

function checks(rows: Permission[]): Checks {
  return new Map(rows.map((row): [string, number] => [
    row.sub_module_id, actions.reduce((bits, [key, , bit]) => row[key] ? bits | bit : bits, 0),
  ]).filter(([, bits]) => bits !== 0));
}

function Checkbox({ label, checked, partial = false, disabled, onChange }: {
  label: string;
  checked: boolean;
  partial?: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  return <StudioCheckbox aria-label={label} checked={partial ? "indeterminate" : checked}
    disabled={disabled} onCheckedChange={(next) => onChange(next === true)} />;
}

type Props = {
  company: Company;
  role: Role;
  options: RoleOptions;
  onClose: () => void;
  onSaved: (message: string) => void;
};

function MatrixEditor({ company, role, options, onClose, onSaved, rows }: Props & { rows: Permission[] }) {
  const [baseline] = useState(() => checks(rows));
  const [draft, setDraft] = useState(() => new Map(baseline));
  const [open, setOpen] = useState(() => {
    const available = options.modules.filter((module) => module.submodules.length);
    const first = available.find((module) => module.code === "SM") ?? available[0];
    return new Set(first ? [first.code] : []);
  });
  const [confirmation, setConfirmation] = useState<"save" | "discard" | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const catalog = options.modules.flatMap((module) => module.submodules);
  const ids = new Set(catalog.map((submodule) => submodule.id));
  const grantable = checks(options.grantable);
  const unknown = [...baseline.keys()].some((id) => !ids.has(id));
  const outsideGrants = [...baseline].some(([id, bits]) => (bits & ~(grantable.get(id) ?? 0)) !== 0);
  const readonly = !role.company_id || !options.can_update || outsideGrants || unknown;
  const dirty = baseline.size !== draft.size || [...baseline].some(([id, bits]) => draft.get(id) !== bits);
  const ready = !readonly && !busy && confirmation === null;
  const description = `${role.role_name} · ${role.company_id ? company.name : "Global"}`;

  function toggle(targetIds: string[], mask: number, enabled: boolean) {
    setDraft((previous) => {
      const updated = new Map(previous);
      for (const id of targetIds) {
        const allowed = (grantable.get(id) ?? 0) & mask;
        const current = updated.get(id) ?? 0;
        const next = enabled ? current | allowed : current & ~allowed;
        if (next) updated.set(id, next);
        else updated.delete(id);
      }
      return updated;
    });
  }

  function close() {
    if (dirty) setConfirmation("discard");
    else onClose();
  }

  async function save() {
    if (readonly || busy || !dirty || draft.size > maxRows) return;
    setBusy(true);
    setError("");
    const permissions = [...draft].map(([sub_module_id, bits]) => Object.assign(
      { sub_module_id },
      Object.fromEntries(actions.map(([key, , bit]) => [key, (bits & bit) !== 0])),
    ));
    try {
      const result = await apiClient<unknown>(`roles/${encodeURIComponent(role.role_id)}/permissions`, {
        method: "PUT",
        headers: { "Content-Type": "application/json", "X-Company-ID": company.id },
        body: JSON.stringify({ permissions }),
      });
      permissionListSchema.parse(result);
      onSaved("Matriks Izin Tersimpan.");
    } catch (error) {
      setError(roleError(error));
      setConfirmation(null);
    } finally { setBusy(false); }
  }

  return <RoleDialog title="Matriks Izin" description={description} wide busy={busy} onClose={close}>
    {readonly && <p className={styles.message} role="status">{unknown
      ? "Katalog submodul berubah. Muat ulang daftar role sebelum mengedit."
      : "Mode lihat."}</p>}
    <TableFrame className={styles.matrixScroll} tableClassName={styles.matrix} label="Matriks Izin">
        <thead><tr>
          <th scope="col">Modul dan Sub-Modul</th>
          {actions.map(([key, title, bit]) => {
            const allowed = catalog.filter(({ id }) => readonly || ((grantable.get(id) ?? 0) & bit) !== 0).map(({ id }) => id);
            const selected = allowed.filter((id) => ((draft.get(id) ?? 0) & bit) !== 0).length;
            return <th scope="col" key={key}>
              <div className={styles.columnHeading}>{title}<Checkbox label={`Pilih Semua ${title}`}
                checked={allowed.length > 0 && selected === allowed.length} partial={selected > 0 && selected < allowed.length}
                disabled={!ready || !allowed.length} onChange={(value) => toggle(allowed, bit, value)} /></div>
            </th>;
          })}
          <th scope="col">Semua</th>
        </tr></thead>
        {options.modules.map((module) => {
          const expanded = open.has(module.code);
          return <tbody key={module.code}>
            <tr className={styles.group}><th scope="rowgroup" colSpan={7}>
              <Button type="button" variant="ghost" className={styles.groupButton} aria-expanded={expanded}
                aria-controls={module.submodules.length ? module.submodules.map(({ id }) => `permission-row-${id}`).join(" ") : `module-detail-${module.code}`}
                onClick={() => setOpen((previous) => {
                  const updated = new Set(previous);
                  if (updated.has(module.code)) updated.delete(module.code);
                  else updated.add(module.code);
                  return updated;
                })}>
                <ChevronRight size={17} className={expanded ? styles.expanded : undefined} aria-hidden="true" />
                <span className={styles.moduleCode}>{module.code}</span> <CellText>{module.name}</CellText>
                <span className={styles.groupCount}>{module.submodules.length} submodul</span>
              </Button>
            </th></tr>
            <tr id={`module-detail-${module.code}`} hidden={!expanded || module.submodules.length > 0}>
              <td colSpan={7} className={styles.moduleEmpty}>Belum ada Sub-Modul.</td>
            </tr>
            {module.submodules.map((submodule) => {
              const bits = draft.get(submodule.id) ?? 0;
              const allowed = grantable.get(submodule.id) ?? 0;
              const selection = readonly ? bits : bits & allowed;
              const total = readonly ? allActions : allowed;
              return <tr id={`permission-row-${submodule.id}`} key={submodule.id} hidden={!expanded}>
                <th scope="row"><CellText formatted={
                  <><span className={styles.subCode}>{submodule.code}</span>{submodule.name}</>
                }>{`${submodule.code} ${submodule.name}`}</CellText></th>
                {actions.map(([key, title, bit]) => <td key={key}>
                  <Checkbox label={`${title} ${submodule.code}`} checked={(bits & bit) !== 0}
                    disabled={!ready || (allowed & bit) === 0}
                    onChange={(value) => toggle([submodule.id], bit, value)} />
                </td>)}
                <td><Checkbox label={`Pilih Semua untuk ${submodule.code}`} checked={!!total && selection === total}
                  partial={selection !== 0 && selection !== total} disabled={!ready || !allowed}
                  onChange={(value) => toggle([submodule.id], allActions, value)} /></td>
              </tr>;
            })}
          </tbody>;
        })}
    </TableFrame>
    {error && <p className={styles.formError} role="alert">{error}</p>}
    {draft.size > maxRows && <p className={styles.formError} role="alert">Maksimal 64 submodul dapat diberi izin dalam satu matriks.</p>}
    {confirmation && <p className={styles.message} role="status">{confirmation === "save"
      ? `Terapkan izin baru untuk ${role.role_name}?` : "Buang perubahan izin yang belum disimpan?"}</p>}
    <div className={styles.formActions}>
      <span role="status" className={styles.dirty}>{dirty ? "Perubahan belum disimpan" : ""}</span>
      {confirmation ? <>
        <Button type="button" variant="outline" disabled={busy} onClick={() => setConfirmation(null)}>Kembali</Button>
        <Button type="button" variant={confirmation === "save" ? "default" : "destructive"} disabled={busy}
          onClick={confirmation === "save" ? save : onClose}>
          {busy && <LoaderCircle size={16} className="spin" aria-hidden="true" />}
          {busy ? "Menyimpan…" : confirmation === "save" ? "Konfirmasi Simpan" : "Buang Perubahan"}
        </Button>
      </> : <>
        <Button type="button" variant="outline" onClick={close}>Tutup</Button>
        {!readonly && <Button type="button" disabled={!dirty || draft.size > maxRows}
          onClick={() => setConfirmation("save")}><Save size={16} aria-hidden="true" /> Simpan Matriks Izin</Button>}
      </>}
    </div>
  </RoleDialog>;
}

export function PermissionMatrix(props: Props) {
  const { company, role, onClose } = props;
  const [retry, setRetry] = useState(0);
  const [loaded, setLoaded] = useState<{ attempt: number; rows: Permission[] } | { attempt: number; error: string }>();
  useEffect(() => {
    const controller = new AbortController();
    apiClient<unknown>(`roles/${encodeURIComponent(role.role_id)}/permissions`, {
      signal: controller.signal, headers: { "X-Company-ID": company.id },
    }).then((json) => permissionListSchema.parse(json))
      .then((rows) => { if (!controller.signal.aborted) setLoaded({ attempt: retry, rows }); })
      .catch((error: unknown) => { if (!controller.signal.aborted) setLoaded({ attempt: retry, error: roleError(error) }); });
    return () => controller.abort();
  }, [company.id, role.role_id, retry]);

  if (loaded?.attempt === retry && "rows" in loaded) return <MatrixEditor {...props} rows={loaded.rows} />;
  const error = loaded?.attempt === retry && "error" in loaded ? loaded.error : undefined;
  return <RoleDialog title="Matriks Izin" description={role.role_name} busy={false} onClose={onClose} wide>
    {error ? <><p className={styles.formError} role="alert">{error}</p>
      <Button type="button" variant="outline" onClick={() => setRetry((value) => value + 1)}>Coba Lagi</Button></> :
      <p className={styles.message} role="status">Memuat Izin Role…</p>}
  </RoleDialog>;
}

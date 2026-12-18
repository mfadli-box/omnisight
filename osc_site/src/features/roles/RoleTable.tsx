"use client";

import { CellText } from "@/components/ui/data-table/CellText";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import { useEffect, useMemo, useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Check, Ellipsis, ListChecks, Pencil, Plus, Trash2, X } from "lucide-react";
import { DataTable } from "@/components/ui/data-table/DataTable";
import { apiClient } from "@/lib/api-client";
import { roleError, roleListSchema, roleOptionsSchema, type Role, type RoleOptions } from "@/features/roles/schema";
import { useCompanyStore } from "@/store/useCompanyStore";
import type { Company } from "@/types/company";
import { PermissionMatrix } from "./PermissionMatrix";
import { BadgeScope, RoleFormDialog } from "./RoleFormDialog";
import styles from "./roles.module.css";

type ActiveDialog = { kind: "create" } | { kind: "edit" | "delete"; role: Role } | { kind: "matrix"; role: Role };
type Load = { version: number; roles: Role[]; options: RoleOptions } | { version: number; error: string };

function RoleDirectory({ company }: { company: Company }) {
  const [version, setVersion] = useState(0);
  const [loaded, setLoaded] = useState<Load>();
  const [dialog, setDialog] = useState<ActiveDialog | null>(null);
  const [toast, setToast] = useState("");

  useEffect(() => {
    const controller = new AbortController();
    const init = { signal: controller.signal, headers: { "X-Company-ID": company.id } };
    Promise.all([apiClient<unknown>("roles", init), apiClient<unknown>("roles/options", init)])
      .then(([list, metadata]) => {
        const roles = roleListSchema.parse(list).filter((role) => role.company_id === null || role.company_id === company.id);
        const options = roleOptionsSchema.parse(metadata);
        if (!controller.signal.aborted) setLoaded({ version, roles, options });
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted) setLoaded({ version, error: roleError(error) });
      });
    return () => controller.abort();
  }, [company.id, version]);

  const result = loaded?.version === version && "roles" in loaded ? loaded : undefined;
  const error = loaded?.version === version && "error" in loaded ? loaded.error : undefined;
  const options = result?.options;
  const columns = useMemo<ColumnDef<Role>[]>(() => [
    { accessorKey: "role_code", header: "Kode", cell: ({ row }) => <span className={styles.roleCode}><CellText>{row.original.role_code}</CellText></span> },
    { accessorKey: "role_name", header: "Nama Role", cell: ({ row }) => <strong><CellText>{row.original.role_name}</CellText></strong> },
    { id: "scope", header: "Cakupan", accessorFn: (role) => role.company_id ? company.name : "Global",
      cell: ({ row }) => <BadgeScope local={!!row.original.company_id} company={company} /> },
    { accessorKey: "description", header: "Deskripsi", cell: ({ row }) => <CellText>{row.original.description || "—"}</CellText> },
    { id: "actions", header: "Tindakan", enableSorting: false, enableColumnFilter: false, enableHiding: false,
      cell: ({ row }) => {
        const role = row.original;
        return <Dropdown.Root>
          <Dropdown.Trigger asChild><Button size="icon" variant="ghost" aria-label={`Tindakan untuk ${role.role_name}`}>
            <Ellipsis size={18} aria-hidden="true" />
          </Button></Dropdown.Trigger>
          <Dropdown.Portal><Dropdown.Content className="header-menu" align="end" sideOffset={5}>
            <Dropdown.Item className="header-menu-item" onSelect={() => setDialog({ kind: "matrix", role })}>
              <ListChecks size={16} aria-hidden="true" /> {role.company_id && options?.can_update ? "Kelola matriks izin" : "Lihat matriks izin"}
            </Dropdown.Item>
            {role.company_id && options?.can_update && <Dropdown.Item className="header-menu-item" onSelect={() => setDialog({ kind: "edit", role })}>
              <Pencil size={16} aria-hidden="true" /> Edit Metadata Role
            </Dropdown.Item>}
            {role.company_id && options?.can_delete && <Dropdown.Item className="header-menu-item" onSelect={() => setDialog({ kind: "delete", role })}>
              <Trash2 size={16} aria-hidden="true" /> Hapus Role
            </Dropdown.Item>}
          </Dropdown.Content></Dropdown.Portal>
        </Dropdown.Root>;
      } },
  ], [company, options]);

  function saved(message: string) {
    setDialog(null);
    setToast(message);
    setVersion((previous) => previous + 1);
  }

  return <section className={styles.directory} aria-labelledby="roles-title">
    <div className="studio-section-heading studio-dashboard-heading">
      <div><h1 id="roles-title">Peran dan Izin</h1><p>{company.name}</p></div>
      {options?.can_create && <Button type="button" onClick={() => setDialog({ kind: "create" })}>
        <Plus size={18} aria-hidden="true" /> Tambah Role
      </Button>}
    </div>
    <Card className={styles.tableCard} aria-busy={!result && !error}>
      {error ? <div className={styles.loadState}><p role="alert">{error}</p>
        <Button type="button" variant="outline" onClick={() => setVersion((value) => value + 1)}>Coba lagi</Button></div> :
        result ? <DataTable columns={columns} data={result.roles} filename="role" canExport={options?.can_export === true} /> :
          <p role="status" className={styles.loadState}>Memuat daftar Role…</p>}
    </Card>
    {dialog && options && (dialog.kind === "matrix" ?
      <PermissionMatrix key={dialog.role.role_id} company={company} role={dialog.role} options={options} onClose={() => setDialog(null)} onSaved={saved} /> :
      <RoleFormDialog company={company} dialog={dialog} onClose={() => setDialog(null)} onSaved={saved} />)}
    {toast && <div className={styles.toast}><Check size={18} aria-hidden="true" /><p role="status">{toast}</p>
      <Button type="button" size="icon" variant="ghost" aria-label="Tutup Notifikasi" onClick={() => setToast("")}><X size={16} /></Button>
    </div>}
  </section>;
}

export function RoleTable() {
  const company = useWorkspaceCompany();
  const activeCompany = useCompanyStore((state) => state.currentCompanyId);
  if (activeCompany !== company.id) return <p role="status" className={styles.loadState}>Menyiapkan sesi perusahaan…</p>;
  return <RoleDirectory key={company.id} company={company} />;
}

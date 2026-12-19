"use client";

import { CellText } from "@/components/ui/data-table/CellText";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import { useEffect, useMemo, useState } from "react";
import type { ColumnDef, PaginationState, SortingState } from "@tanstack/react-table";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Check, Ellipsis, KeyRound, MapPin, Pencil, Plus, Power, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { DataTable } from "@/components/ui/data-table/DataTable";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { NativeSelect } from "@/components/ui/native-select";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import type { Company } from "@/types/company";
import { apiClient } from "@/lib/api-client";
import {
  statusLabels, userError, userOptionsSchema, userPageSchema, userStatusSchema,
  type UserOptions, type UserPage, type UserRecord, type UserStatus,
} from "@/features/users/schema";
import { useCompanyStore } from "@/store/useCompanyStore";
import { AreaAccessDialog } from "./AreaAccessDialog";
import { UserFormDialog, type UserDialog } from "./UserFormDialog";
import styles from "./users.module.css";

type Load<T> = { key: string; value: T } | { key: string; error: string };
const dateFormat = new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeZone: "Asia/Jakarta" });
const statusColor = { ACTIVE: styles.active, INACTIVE: styles.inactive, SUSPENDED: styles.suspended };
const sortable = { enableMultiSort: false, enableColumnFilter: false };
const displayOnly = { enableSorting: false, enableColumnFilter: false };
const ignore = () => {};

function Directory({ company }: { company: Company }) {
  const [pagination, setPagination] = useState<PaginationState>({ pageIndex: 0, pageSize: 10 });
  const [sorting, setSorting] = useState<SortingState>([]);
  const [search, setSearch] = useState("");
  const [role, setRole] = useState("");
  const [status, setStatus] = useState<UserStatus | "">("");
  const [refresh, setRefresh] = useState(0);
  const [response, setResponse] = useState<Load<UserPage>>();
  const [optionResponse, setOptionResponse] = useState<Load<UserOptions>>();
  const [dialog, setDialog] = useState<UserDialog | null>(null);
  const [areaUser, setAreaUser] = useState<UserRecord | null>(null);
  const [toast, setToast] = useState("");
  const order = sorting[0];
  const params = new URLSearchParams({
    page: String(pagination.pageIndex + 1),
    page_size: String(pagination.pageSize),
  });
  if (search.trim()) params.set("q", search.trim());
  if (role) params.set("role_id", role);
  if (status) params.set("status", status);
  if (order) {
    params.set("sort", order.id);
    params.set("desc", String(order.desc));
  }
  const path = `users?${params}`;
  const requestKey = `${refresh}:${path}`;
  const optionsKey = String(refresh);

  useEffect(() => {
    const request = new AbortController();
    apiClient<unknown>(path, { signal: request.signal, headers: { "X-Company-ID": company.id } })
      .then((data) => userPageSchema.parse(data))
      .then((value) => {
        if (request.signal.aborted) return;
        const lastPageIndex = Math.max(0, Math.ceil(value.total / value.page_size) - 1);
        if (value.page - 1 > lastPageIndex) {
          setPagination({ pageIndex: lastPageIndex, pageSize: value.page_size });
          return;
        }
        setResponse({ key: requestKey, value });
      })
      .catch((error: unknown) => {
        if (!request.signal.aborted) setResponse({ key: requestKey, error: userError(error) });
      });
    return () => request.abort();
  }, [company.id, path, requestKey]);

  useEffect(() => {
    const request = new AbortController();
    apiClient<unknown>("users/options", { signal: request.signal, headers: { "X-Company-ID": company.id } })
      .then((data) => userOptionsSchema.parse(data))
      .then((value) => {
        if (!request.signal.aborted) setOptionResponse({ key: optionsKey, value });
      })
      .catch((error: unknown) => {
        if (!request.signal.aborted) setOptionResponse({ key: optionsKey, error: userError(error) });
      });
    return () => request.abort();
  }, [company.id, optionsKey]);

  const page = response?.key === requestKey && "value" in response ? response.value : undefined;
  const options = optionResponse?.key === optionsKey && "value" in optionResponse ? optionResponse.value : undefined;
  const error = (response?.key === requestKey && "error" in response ? response.error : "") ||
    (optionResponse?.key === optionsKey && "error" in optionResponse ? optionResponse.error : "");
  const columns = useMemo<ColumnDef<UserRecord>[]>(() => {
    const roleLabels = new Map(options?.roles.map((item) => [item.role_id, item.role_name]));
    const areas = new Map(options?.areas.map((item) => [item.id, item.name]));
    const placement = (user: UserRecord) => !user.primary_company_id ? "—" : [
      company.name,
      user.primary_area_id ? areas.get(user.primary_area_id) : undefined,
    ].filter(Boolean).join(" · ");

    const result: ColumnDef<UserRecord>[] = [
      { accessorKey: "username", header: "Username", ...sortable,
        cell: ({ row }) => <strong><CellText>{row.original.username}</CellText></strong> },
      { id: "full_name", header: "Nama dan Email", ...sortable,
        accessorFn: (user) => [user.full_name, user.email].filter(Boolean).join(" · "),
      },
      { id: "placement", header: "Penempatan Utama", accessorFn: placement, ...displayOnly },
      { id: "status", header: "Status", accessorFn: (user) => statusLabels[user.status], ...sortable,
        cell: ({ row }) => <Badge className={statusColor[row.original.status]}>{statusLabels[row.original.status]}</Badge> },
      { id: "created_at", header: "Tanggal Dibuat", ...sortable,
        accessorFn: (user) => dateFormat.format(new Date(user.created_at)) },
      { id: "roles", header: "Akses Role", ...displayOnly,
        accessorFn: (user) => user.role_assignments.map((entry) => roleLabels.get(entry.role_id) ?? "Role terdaftar").join(", ") || "—" },
    ];
    if (options?.can_update || options?.can_view_area_access) result.push({
      id: "actions", header: "Tindakan", ...displayOnly, enableHiding: false,
      cell: ({ row }) => {
        const showAreas = options.can_view_area_access && row.original.user_id !== options.actor_id;
        if (!showAreas && !options.can_update) return null;
        return <Dropdown.Root>
          <Dropdown.Trigger asChild>
            <Button variant="outline" size="icon" aria-label={`Tindakan untuk ${row.original.username}`}><Ellipsis size={18} aria-hidden="true" /></Button>
          </Dropdown.Trigger>
          <Dropdown.Portal><Dropdown.Content className="header-menu" align="end" sideOffset={5}>
            {showAreas && <Dropdown.Item className="header-menu-item" onSelect={() => setAreaUser(row.original)}>
              <MapPin size={16} aria-hidden="true" /> Akses Area
            </Dropdown.Item>}
            {options.can_update && <>
              <Dropdown.Item className="header-menu-item" onSelect={() => setDialog({ kind: "edit", user: row.original })}>
                <Pencil size={16} aria-hidden="true" /> Edit Pengguna
              </Dropdown.Item>
              <Dropdown.Item className="header-menu-item" onSelect={() => setDialog({ kind: "password", user: row.original })}>
                <KeyRound size={16} aria-hidden="true" /> Reset Kata Sandi Lokal
              </Dropdown.Item>
              <Dropdown.Item className="header-menu-item" onSelect={() => setDialog({ kind: "status", user: row.original })}>
                <Power size={16} aria-hidden="true" /> {row.original.status === "ACTIVE" ? "Non-Aktifkan" : "Aktifkan"}
              </Dropdown.Item>
            </>}
          </Dropdown.Content></Dropdown.Portal>
        </Dropdown.Root>;
      },
    });
    return result;
  }, [company.name, options]);

  function firstPage() {
    setPagination((current) => ({ ...current, pageIndex: 0 }));
  }

  return <section className={styles.directory} aria-labelledby="users-title">
    <div className="studio-section-heading studio-dashboard-heading">
      <div><h1 id="users-title">Manajemen Pengguna</h1><p>{company.name}</p></div>
      {options?.can_create && <Button onClick={() => setDialog({ kind: "create" })}>
        <Plus size={18} aria-hidden="true" /> Tambah Pengguna
      </Button>}
    </div>
    <Card className={styles.tableCard} aria-label="Daftar pengguna">
      {error ? <div className={styles.loadState}>
        <FieldError>{error}</FieldError>
        <Button variant="outline" onClick={() => setRefresh((value) => value + 1)}>Coba lagi</Button>
      </div> : <>
        <div className={styles.filters}>
          <Field>
            <FieldLabel htmlFor="user-status-filter">Status Pengguna</FieldLabel>
            <NativeSelect id="user-status-filter" value={status} onChange={(event) => {
              setStatus(userStatusSchema.safeParse(event.target.value).data ?? ""); firstPage();
            }}>
              <option value="">Semua Status</option>
              {Object.entries(statusLabels).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
            </NativeSelect>
          </Field>
          <SearchableCombobox label="Filter Role" value={role} options={(options?.roles ?? []).map((entry) =>
            ({ id: entry.role_id, name: `${entry.role_name} · ${entry.role_code}` }))}
            disabled={!options} onChange={(id) => { setRole(id); firstPage(); }} />
        </div>
        {(!page || !options) && <p className={styles.progress} role="status">Memuat Daftar Pengguna…</p>}
        <div className={styles.results} aria-busy={!page || !options}>
          <DataTable columns={columns} data={page && options ? page.items : []} filename="pengguna"
            canExport={!!page && options?.can_export === true} emptyMessage={!page || !options ? "Memuat data…" : "Belum ada pengguna yang cocok."}
            server={{
              rowCount: page?.total ?? 0, pagination, onPaginationChange: setPagination,
              sorting, onSortingChange: (update) => {
                setSorting((current) => typeof update === "function" ? update(current) : update);
                firstPage();
              },
              globalFilter: search, onGlobalFilterChange: setSearch,
              columnFilters: [], onColumnFiltersChange: ignore,
            }} />
        </div>
      </>}
    </Card>
    {areaUser && options && <AreaAccessDialog user={areaUser} company={company} editable={options.can_manage_area_access}
      close={() => setAreaUser(null)} saved={() => {
        setAreaUser(null); setToast("Akses area berhasil diperbarui."); setRefresh((value) => value + 1);
      }} />}
    {dialog && options && <UserFormDialog dialog={dialog} company={company} options={options}
      onClose={() => setDialog(null)} onSaved={(message) => {
        setDialog(null); setToast(message); setRefresh((value) => value + 1);
      }} />}
    {toast && <div className={styles.toast}><Check size={18} aria-hidden="true" /><p role="status">{toast}</p>
      <Button variant="outline" size="icon" aria-label="Tutup notifikasi" onClick={() => setToast("")}><X size={16} aria-hidden="true" /></Button></div>}
  </section>;
}

export function UserTable() {
  const company = useWorkspaceCompany();
  const activeCompany = useCompanyStore((state) => state.currentCompanyId);
  if (activeCompany !== company.id) {
    return <p role="status" className={styles.loadState}>Menyiapkan sesi perusahaan…</p>;
  }
  return <Directory key={company.id} company={company} />;
}

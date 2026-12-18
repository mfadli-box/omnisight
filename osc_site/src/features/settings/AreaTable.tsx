"use client";

import { CellText } from "@/components/ui/data-table/CellText";
import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/native-select";
import { Field, FieldLabel } from "@/components/ui/field";
import { Card } from "@/components/ui/card";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import { useMemo, useState } from "react";
import { functionalUpdate, type ColumnDef, type ColumnFiltersState, type PaginationState, type SortingState } from "@tanstack/react-table";
import { MapPin, Pencil, Plus } from "lucide-react";
import { DataTable } from "@/components/ui/data-table/DataTable";
import { areaPageSchema, settingsError, settingsOptionsSchema, type AreaRecord } from "@/features/settings/schema";
import { useCompanyStore } from "@/store/useCompanyStore";
import type { Company } from "@/types/company";
import { AreaFormDialog } from "./AreaFormDialog";
import { SettingsError, SettingsSkeleton, SettingsToast, StatusBadge, useSettingsNotice } from "./SettingsUi";
import { useSettingsResource } from "./useSettingsResource";
import styles from "./settings.module.css";

function AreaDirectory({ company }: { company: Company }) {
  const [dialog, setDialog] = useState<{ record: AreaRecord | null } | null>(null);
  const [pagination, setPagination] = useState<PaginationState>({ pageIndex: 0, pageSize: 10 });
  const [sorting, setSorting] = useState<SortingState>([]);
  const [filters, setFilters] = useState<ColumnFiltersState>([]);
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState("");
  const notices = useSettingsNotice();

  const params = new URLSearchParams({ page: String(pagination.pageIndex + 1), page_size: String(pagination.pageSize) });
  if (status) params.set("is_active", status);
  if (sorting[0]) {
    params.set("sort", sorting[0].id);
    params.set("desc", String(sorting[0].desc));
  }
  if (search.trim()) params.set("q", search.trim());
  for (const filter of filters) {
    if (typeof filter.value === "string" && filter.value.trim()) {
      params.set(filter.id === "area_code" ? "code" : "name", filter.value.trim());
    }
  }

  const options = useSettingsResource(company.id, "companies/options", settingsOptionsSchema.parse);
  const areas = useSettingsResource(company.id, `areas?${params}`, areaPageSchema.parse);
  const scopeError = areas.data?.items.some((area) => area.company_id !== company.id);
  const canUpdate = options.data?.can_update_area === true;

  const columns = useMemo<ColumnDef<AreaRecord>[]>(() => [
    { accessorKey: "area_code", header: "Kode Area", cell: ({ row }) => <span className={styles.code}><CellText>{row.original.area_code}</CellText></span> },
    { accessorKey: "area_name", header: "Nama Area" },
    { id: "is_active", accessorFn: (row) => row.is_active ? "Aktif" : "Non-Aktif", header: "Status", enableColumnFilter: false,
      cell: ({ row }) => <StatusBadge active={row.original.is_active} /> },
    ...(canUpdate ? [{
      id: "actions", header: "Aksi", enableHiding: false,
      cell: ({ row }) => <Button type="button" size="icon" variant="outline" aria-label={`Edit ${row.original.area_code}`}
        title={`Edit ${row.original.area_code}`} onClick={() => setDialog({ record: row.original })}><Pencil size={16} /></Button>,
    } satisfies ColumnDef<AreaRecord>] : []),
  ], [canUpdate]);

  function resetPage() {
    setPagination((previous) => previous.pageIndex === 0 ? previous : { ...previous, pageIndex: 0 });
  }

  function saved(record: AreaRecord) {
    areas.update((previous) => ({
      ...previous,
      items: previous.items.map((item) => item.area_id === record.area_id ? record : item),
    }));
    if (!dialog?.record || status || search || filters.length) resetPage();
    areas.refresh();
    notices.setNotice({ message: dialog?.record ? "Area berhasil diperbarui." : "Area berhasil ditambahkan." });
    setDialog(null);
  }

  return <section className={styles.directory} aria-labelledby="areas-title">
    <header className="studio-section-heading studio-dashboard-heading">
      <div><h1 id="areas-title">Manajemen Area</h1><p className={styles.scope}><MapPin size={15} aria-hidden="true" /> {company.name}</p></div>
      {options.data?.can_create_area && <Button type="button" onClick={() => setDialog({ record: null })}>
        <Plus size={18} aria-hidden="true" /> Tambah Area
      </Button>}
    </header>
    <Card className={styles.tableCard}>
      {options.failed ? <SettingsError message={settingsError(options.error, "area")} retry={options.refresh} /> :
        options.data ? <>
          <Field className={styles.filter}>
            <FieldLabel htmlFor="area-status">Status Area</FieldLabel>
            <NativeSelect id="area-status" value={status} onChange={(event) => { setStatus(event.target.value); resetPage(); }}>
              <option value="">Semua Status</option>
              <option value="true">Aktif</option>
              <option value="false">Non-Aktif</option>
            </NativeSelect>
          </Field>
          {(areas.failed || scopeError) && <SettingsError message={scopeError ? "Respons area tidak sesuai dengan perusahaan aktif." : settingsError(areas.error, "area")}
            retry={areas.refresh} />}
          <DataTable columns={columns} data={scopeError ? [] : areas.data?.items ?? []} filename="area"
            loading={!areas.data && !areas.failed} canExport={!!areas.data && !scopeError && options.data.can_export}
            emptyMessage="Tidak ada area yang cocok." server={{
              rowCount: scopeError ? 0 : areas.latestData?.total ?? 0,
              pagination, onPaginationChange: setPagination,
              sorting, onSortingChange: (next) => {
                setSorting((previous) => functionalUpdate(next, previous).slice(-1));
                resetPage();
              },
              columnFilters: filters, onColumnFiltersChange: (next) => { setFilters(next); resetPage(); },
              globalFilter: search, onGlobalFilterChange: setSearch,
            }} />
        </> : <SettingsSkeleton />}
    </Card>
    {dialog && <AreaFormDialog record={dialog.record} company={company} close={() => setDialog(null)} saved={saved}
      notifyError={(message) => notices.setNotice({ message, error: true })} />}
    {notices.notice && <SettingsToast notice={notices.notice} dismiss={notices.dismiss} />}
  </section>;
}

export function AreaTable() {
  const company = useWorkspaceCompany();
  const activeCompany = useCompanyStore((state) => state.currentCompanyId);
  return activeCompany === company.id ? <AreaDirectory key={company.id} company={company} /> : <SettingsSkeleton />;
}

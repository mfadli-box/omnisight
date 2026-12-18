"use client";

import { Button } from "@/components/ui/button";
import { CellText } from "@/components/ui/data-table/CellText";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import Link from "next/link";
import { useMemo, useState } from "react";
import type { ColumnDef, ColumnFiltersState, PaginationState, SortingState } from "@tanstack/react-table";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Ellipsis, Eye, MapPin, Pencil, Plus } from "lucide-react";
import { Card } from "@/components/ui/card";
import { DataTable } from "@/components/ui/data-table/DataTable";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { storeOptionsSchema, storePageSchema, type Store } from "@/features/cmdb/schema";
import { useCompanyStore } from "@/store/useCompanyStore";
import type { Company } from "@/types/company";
import { StoreFormDialog } from "./StoreFormDialog";
import { DismissToast, StatusBadge, StoreSkeleton, StoreToast } from "./StoreUI";
import { useCmdbResource } from "./useCmdbResource";
import styles from "./stores.module.css";

type StoreDialog = { kind: "create" } | { kind: "edit"; store: Store };
const displayOnly = { enableSorting: false, enableColumnFilter: false };

function StoreDirectory({ company }: { company: Company }) {
  const [pagination, setPagination] = useState<PaginationState>({ pageIndex: 0, pageSize: 10 });
  const [sorting, setSorting] = useState<SortingState>([]);
  const [columnFilters, setColumnFilters] = useState<ColumnFiltersState>([]);
  const [search, setSearch] = useState("");
  const [area, setArea] = useState("");
  const [revision, setRevision] = useState(0);
  const [toast, setToast] = useState("");
  const [dialog, setDialog] = useState<StoreDialog>();
  const optionsResult = useCmdbResource(company.id, "cmdb/stores/options", storeOptionsSchema, revision);
  const options = optionsResult?.data;
  const selectedArea = options?.areas.some(({ id }) => id === area) ? area : "";
  const params = new URLSearchParams({ page: String(pagination.pageIndex + 1), page_size: String(pagination.pageSize) });
  if (selectedArea) params.set("area_id", selectedArea);
  if (search.trim()) params.set("q", search.trim());
  const nameFilter = columnFilters.find((filter) => filter.id === "store_name")?.value;
  if (typeof nameFilter === "string" && nameFilter.trim()) params.set("store_name", nameFilter.trim());
  if (sorting[0]) {
    params.set("sort", sorting[0].id);
    params.set("desc", String(sorting[0].desc));
  }
  const pageResult = useCmdbResource(company.id, `cmdb/stores?${params}`, storePageSchema, revision);
  const page = pageResult?.data;
  const failure = pageResult?.error ?? optionsResult?.error;
  const loading = !failure && (!page || !options);

  const columns = useMemo<ColumnDef<Store>[]>(() => [
    { accessorKey: "store_code", header: "Kode toko", enableColumnFilter: false, enableMultiSort: false,
      cell: ({ row }) => <Link className={styles.codeLink} href={`/cmdb/stores/${row.original.store_code}`}>{row.original.store_code}</Link> },
    { accessorKey: "store_name", header: "Nama toko", enableMultiSort: false,
      cell: ({ row }) => <strong><CellText>{row.original.store_name}</CellText></strong> },
    { id: "area_code", header: "Area / Regional", enableColumnFilter: false, enableMultiSort: false,
      accessorFn: (store) => `${store.area_code} · ${store.area_name}`,
      cell: ({ getValue }) => <span className={styles.areaCell}><MapPin size={15} aria-hidden="true" /><CellText>{getValue<string>()}</CellText></span> },
    { accessorKey: "ip_address", header: "Alamat IP", ...displayOnly,
      cell: ({ row }) => <span className={styles.mono}>{row.original.ip_address ?? "—"}</span> },
    { id: "phone", header: "Handphone", ...displayOnly,
      accessorFn: (store) => [store.phone_type, store.phone_number].filter(Boolean).join(" · "),
      cell: ({ getValue }) => <CellText>{getValue<string>() || "—"}</CellText> },
    { accessorKey: "status", header: "Status", enableColumnFilter: false, enableMultiSort: false,
      cell: ({ row }) => <StatusBadge status={row.original.status} /> },
    { id: "actions", header: "Tindakan", ...displayOnly, enableHiding: false,
      cell: ({ row }) => <Dropdown.Root>
        <Dropdown.Trigger asChild><Button variant="ghost" size="icon" aria-label={`Tindakan untuk ${row.original.store_code}`}><Ellipsis size={18} /></Button></Dropdown.Trigger>
        <Dropdown.Portal><Dropdown.Content className="header-menu" align="end" sideOffset={6}>
          <Dropdown.Item asChild><Link href={`/cmdb/stores/${row.original.store_code}`} className="header-menu-item"><Eye size={16} /> Lihat detail</Link></Dropdown.Item>
          {options?.can_update && <Dropdown.Item className="header-menu-item" onSelect={() => setDialog({ kind: "edit", store: row.original })}><Pencil size={16} /> Edit toko</Dropdown.Item>}
        </Dropdown.Content></Dropdown.Portal>
      </Dropdown.Root> },
  ], [options?.can_update]);

  function resetPage() { setPagination((current) => ({ ...current, pageIndex: 0 })); }
  function reload() { setToast(""); setRevision((current) => current + 1); }

  return <section className={styles.workspace} aria-labelledby="stores-title">
    <header className="studio-section-heading studio-dashboard-heading">
      <div><h1 id="stores-title">Aset toko</h1><p>{company.name}</p></div>
      {options?.can_create && options.areas.length > 0 && <Button onClick={() => setDialog({ kind: "create" })}><Plus size={18} /> Tambah toko</Button>}
    </header>
    {options && !options.areas.length && <p role="status">Belum ada akses area. Hubungi administrator perusahaan untuk menetapkan area toko.</p>}
    {options && options.areas.length > 0 && !options.can_create && <p role="status">Anda tidak memiliki izin menambah toko di perusahaan ini.</p>}
    <Card className={styles.tableCard} aria-busy={loading}>
      <div className={styles.filters}>
        <SearchableCombobox label="Filter area" emptyLabel="Semua area" options={options?.areas.map(({ id, code, name }) => ({ id, name: `${code} · ${name}` })) ?? []}
          value={selectedArea} disabled={!options} onChange={(id) => { setArea(id); resetPage(); }} />
      </div>
      {loading && <StoreSkeleton message="Memuat daftar toko" />}
      <DataTable columns={columns} data={page && options && !failure ? page.items : []} filename="aset-toko"
        canExport={!!page && !failure && options?.can_export === true}
        emptyMessage={failure ? "Daftar toko tidak tersedia." : loading ? "Memuat data…" : "Belum ada toko yang cocok."}
        server={{
          rowCount: page?.total ?? 0, pagination, onPaginationChange: setPagination,
          sorting, onSortingChange: (updater) => { setSorting(updater); resetPage(); },
          columnFilters, onColumnFiltersChange: (updater) => { setColumnFilters(updater); resetPage(); },
          globalFilter: search, onGlobalFilterChange: setSearch,
        }} />
    </Card>
    {dialog && options && <StoreFormDialog company={company} areas={options.areas} initialArea={selectedArea}
      store={dialog.kind === "edit" ? dialog.store : undefined} onClose={() => setDialog(undefined)} onSaved={(message) => {
        setDialog(undefined); resetPage(); reload(); setToast(message);
      }} />}
    {failure ? <StoreToast message={failure} error><Button variant="outline" onClick={reload}>Coba lagi</Button></StoreToast>
      : toast && <StoreToast message={toast}><DismissToast onDismiss={() => setToast("")} /></StoreToast>}
  </section>;
}

export function StoreTable() {
  const company = useWorkspaceCompany();
  const activeCompany = useCompanyStore((state) => state.currentCompanyId);
  return activeCompany === company.id ? <StoreDirectory key={company.id} company={company} />
    : <StoreSkeleton message="Menyiapkan sesi perusahaan" />;
}

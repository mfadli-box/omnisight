"use client";

import { Button } from "@/components/ui/button";
import { useCallback, useState, type ReactNode } from "react";
import { ArrowDown, ArrowDownUp, ArrowUp } from "lucide-react";
import {
  type ColumnDef, type ColumnFiltersState, type OnChangeFn, type PaginationState,
  type SortingState, type VisibilityState, flexRender, getCoreRowModel,
  getFilteredRowModel, getPaginationRowModel, getSortedRowModel, useReactTable,
} from "@tanstack/react-table";
import { DataTableToolbar } from "./DataTableToolbar";
import { DataTablePagination } from "./DataTablePagination";
import { CellText } from "./CellText";
import { TableFrame } from "./TableFrame";
import styles from "./data-table.module.css";

export type ServerTableState = {
  rowCount: number;
  pagination: PaginationState;
  onPaginationChange: OnChangeFn<PaginationState>;
  sorting: SortingState;
  onSortingChange: OnChangeFn<SortingState>;
  columnFilters: ColumnFiltersState;
  onColumnFiltersChange: OnChangeFn<ColumnFiltersState>;
  globalFilter: string;
  onGlobalFilterChange: OnChangeFn<string>;
};

type Props<T, TValue> = {
  columns: ColumnDef<T, TValue>[];
  data: T[];
  filename?: string;
  server?: ServerTableState;
  canExport?: boolean;
  loading?: boolean;
  emptyMessage?: string;
  searchPlaceholder?: string;
  tableLabel?: string;
  actions?: ReactNode;
};

export function DataTable<T, TValue = unknown>({
  columns, data, filename = "export", server, canExport = true, loading = false,
  emptyMessage = "Belum ada data untuk ditampilkan.", searchPlaceholder = "Cari data…", tableLabel, actions,
}: Props<T, TValue>) {
  const [sorting, setSorting] = useState<SortingState>([]);
  const [filters, setFilters] = useState<ColumnFiltersState>([]);
  const [search, setSearch] = useState("");
  const [visibility, setVisibility] = useState<VisibilityState>({});
  const [pagination, setPagination] = useState<PaginationState>({ pageIndex: 0, pageSize: 10 });
  const onGlobalFilterChange = server?.onGlobalFilterChange;
  const onPaginationChange = server?.onPaginationChange ?? setPagination;
  const onSearch = useCallback((value: string) => {
    (onGlobalFilterChange ?? setSearch)(value);
    onPaginationChange((previous) => ({ ...previous, pageIndex: 0 }));
  }, [onGlobalFilterChange, onPaginationChange]);

  const table = useReactTable({
    data, columns,
    defaultColumn: {
      cell: ({ renderValue }) => <CellText>{String(renderValue() ?? "")}</CellText>,
    },
    state: {
      sorting: server?.sorting ?? sorting,
      columnFilters: server?.columnFilters ?? filters,
      globalFilter: server?.globalFilter ?? search,
      columnVisibility: visibility,
      pagination: server?.pagination ?? pagination,
    },
    onSortingChange: server?.onSortingChange ?? setSorting,
    onColumnFiltersChange: server?.onColumnFiltersChange ?? setFilters,
    onGlobalFilterChange: server?.onGlobalFilterChange ?? setSearch,
    onColumnVisibilityChange: setVisibility,
    onPaginationChange,
    manualPagination: !!server,
    manualFiltering: !!server,
    manualSorting: !!server,
    rowCount: server?.rowCount,
    getCoreRowModel: getCoreRowModel(),
    getFilteredRowModel: getFilteredRowModel(),
    getSortedRowModel: getSortedRowModel(),
    getPaginationRowModel: getPaginationRowModel(),
  });

  const total = server?.rowCount ?? table.getFilteredRowModel().rows.length;
  const visibleColumns = table.getVisibleLeafColumns();
  const rows = table.getRowModel().rows;
  const filtered = !!table.getState().globalFilter || table.getState().columnFilters.length > 0;

  return (
    <div className={styles.dataTable}>
      <DataTableToolbar table={table} filename={filename} search={table.getState().globalFilter}
        onSearch={onSearch} searchPlaceholder={searchPlaceholder} serverSide={!!server} canExport={canExport}
        actions={actions} />
      <TableFrame label={tableLabel}>
        <thead>
          {table.getHeaderGroups().map((group) => <tr key={group.id}>
            {group.headers.map((header) => {
              const direction = header.column.getIsSorted();
              const SortIcon = direction === "asc" ? ArrowUp : direction === "desc" ? ArrowDown : ArrowDownUp;
              const label = header.column.columnDef.header;
              const title = typeof label === "string" ? <CellText>{label}</CellText> : flexRender(label, header.getContext());
              return <th key={header.id} colSpan={header.colSpan} scope={header.colSpan > 1 ? "colgroup" : "col"}
                aria-sort={direction === "asc" ? "ascending" : direction === "desc" ? "descending" : undefined}>
                {!header.isPlaceholder && (header.column.getCanSort()
                  ? <Button type="button" variant="ghost" className={styles.sort} onClick={header.column.getToggleSortingHandler()}>
                      {title}<SortIcon size={13} aria-hidden="true" />
                    </Button>
                  : title)}
              </th>;
            })}
          </tr>)}
        </thead>
        <tbody aria-busy={loading}>
          {loading ? Array.from({ length: 4 }, (_, index) => (
            <tr key={index} aria-hidden="true">{visibleColumns.map((column) => <td key={column.id}>
              <div className="h-4 w-3/4 rounded bg-[var(--soft)] motion-safe:animate-pulse" />
            </td>)}</tr>
          )) : rows.length ? rows.map((row) => (
            <tr key={row.id}>{row.getVisibleCells().map((cell) => <td key={cell.id}>
              {flexRender(cell.column.columnDef.cell, cell.getContext())}
            </td>)}</tr>
          )) : <tr><td colSpan={Math.max(1, visibleColumns.length)} className={styles.empty}>
            <CellText>{filtered ? "Tidak ada data yang cocok." : emptyMessage}</CellText>
          </td></tr>}
        </tbody>
      </TableFrame>
      {loading && <span className="sr-only" role="status">Memuat data…</span>}
      <DataTablePagination table={table} total={total} />
    </div>
  );
}

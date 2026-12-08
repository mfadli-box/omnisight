"use client";
import { useCallback, useState } from "react";
import {
  type ColumnDef, type ColumnFiltersState, type OnChangeFn, type PaginationState,
  type SortingState, type VisibilityState, flexRender, getCoreRowModel,
  getFilteredRowModel, getPaginationRowModel, getSortedRowModel, useReactTable,
} from "@tanstack/react-table";
import { DataTableToolbar } from "./DataTableToolbar";
import { DataTablePagination } from "./DataTablePagination";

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

export function DataTable<T, TValue = unknown>({ columns, data, filename = "export", server, canExport = true, loading = false, emptyMessage = "Belum ada data untuk ditampilkan." }: {
  columns: ColumnDef<T, TValue>[];
  data: T[];
  filename?: string;
  server?: ServerTableState;
  canExport?: boolean;
  loading?: boolean;
  emptyMessage?: string;
}) {
  const [sorting, setSorting] = useState<SortingState>([]);
  const [filters, setFilters] = useState<ColumnFiltersState>([]);
  const [search, setSearch] = useState("");
  const [visibility, setVisibility] = useState<VisibilityState>({});
  const [pagination, setPagination] = useState<PaginationState>({ pageIndex: 0, pageSize: 10 });
  const onGlobalFilterChange = server?.onGlobalFilterChange;
  const onPaginationChange = server?.onPaginationChange;
  const onSearch = useCallback((value: string) => {
    if (onGlobalFilterChange) {
      onGlobalFilterChange(value);
      onPaginationChange?.((previous) => ({ ...previous, pageIndex: 0 }));
    } else {
      setSearch(value);
      setPagination((previous) => ({ ...previous, pageIndex: 0 }));
    }
  }, [onGlobalFilterChange, onPaginationChange]);
  const table = useReactTable({
    data, columns,
    state: { sorting: server?.sorting ?? sorting, columnFilters: server?.columnFilters ?? filters, globalFilter: server?.globalFilter ?? search, columnVisibility: visibility, pagination: server?.pagination ?? pagination },
    onSortingChange: server?.onSortingChange ?? setSorting,
    onColumnFiltersChange: server?.onColumnFiltersChange ?? setFilters,
    onGlobalFilterChange: server?.onGlobalFilterChange ?? setSearch,
    onColumnVisibilityChange: setVisibility,
    onPaginationChange: server?.onPaginationChange ?? setPagination,
    manualPagination: !!server, manualFiltering: !!server, manualSorting: !!server,
    rowCount: server?.rowCount,
    getCoreRowModel: getCoreRowModel(), getFilteredRowModel: getFilteredRowModel(),
    getSortedRowModel: getSortedRowModel(), getPaginationRowModel: getPaginationRowModel(),
  });
  const total = server?.rowCount ?? table.getFilteredRowModel().rows.length;
  return <><DataTableToolbar table={table} filename={filename} search={server?.globalFilter ?? search} onSearch={onSearch} serverSide={!!server} canExport={canExport} />
    <div className="table-scroll"><table><thead>{table.getHeaderGroups().map((group) => <tr key={group.id}>{group.headers.map((header) => <th key={header.id} colSpan={header.colSpan} aria-sort={header.column.getIsSorted() === "asc" ? "ascending" : header.column.getIsSorted() === "desc" ? "descending" : undefined}>
      {!header.isPlaceholder && <>{header.column.getCanSort() ? <button className="sort" onClick={header.column.getToggleSortingHandler()}>{flexRender(header.column.columnDef.header, header.getContext())} {header.column.getIsSorted() === "asc" ? "↑" : header.column.getIsSorted() === "desc" ? "↓" : "↕"}</button> : flexRender(header.column.columnDef.header, header.getContext())}
      {header.column.getCanFilter() && <input aria-label={`Filter ${typeof header.column.columnDef.header === "string" ? header.column.columnDef.header : header.column.id}`} placeholder="Filter…" value={(header.column.getFilterValue() as string) ?? ""} onChange={(event) => header.column.setFilterValue(event.target.value)} />}</>}
    </th>)}</tr>)}</thead><tbody aria-busy={loading}>
      {loading ? Array.from({ length: 4 }, (_, index) => <tr key={index} aria-hidden="true">
        {table.getVisibleLeafColumns().map((column) => <td key={column.id}><div className="h-4 w-3/4 rounded bg-[var(--soft)] motion-safe:animate-pulse" /></td>)}
      </tr>) : table.getRowModel().rows.length ? table.getRowModel().rows.map((row) => <tr key={row.id}>{row.getVisibleCells().map((cell) => <td key={cell.id}>{flexRender(cell.column.columnDef.cell, cell.getContext())}</td>)}</tr>) : <tr><td colSpan={Math.max(1, table.getVisibleLeafColumns().length)} className="empty">{emptyMessage}</td></tr>}</tbody></table></div>
    {loading && <span className="sr-only" role="status">Memuat data…</span>}
    <DataTablePagination table={table} total={total} />
  </>;
}

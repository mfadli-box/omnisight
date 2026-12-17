"use client";

import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/native-select";
import { Input } from "@/components/ui/input";
import { useEffect, useState, type ReactNode } from "react";
import type { Column, RowData, Table } from "@tanstack/react-table";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import * as Popover from "@radix-ui/react-popover";
import { Columns3, Download, ListFilter, Search } from "lucide-react";
import { exportToCSV, exportToJSON, exportToXLSX } from "./exportUtils";
import styles from "./data-table.module.css";

declare module "@tanstack/react-table" {
  // eslint-disable-next-line @typescript-eslint/no-unused-vars -- Parameter mengikuti deklarasi TanStack.
  interface ColumnMeta<TData extends RowData, TValue> {
    filterOptions?: { value: string; label: string }[];
  }
}

type Props<T> = {
  table: Table<T>;
  filename: string;
  search: string;
  onSearch: (value: string) => void;
  searchPlaceholder: string;
  serverSide: boolean;
  canExport: boolean;
  actions?: ReactNode;
};

function labelFor<T>(column: Column<T, unknown>) {
  return typeof column.columnDef.header === "string" ? column.columnDef.header : column.id;
}

export function DataTableToolbar<T>({
  table, filename, search, onSearch, searchPlaceholder, serverSide, canExport, actions,
}: Props<T>) {
  const [input, setInput] = useState(search);
  const [error, setError] = useState("");
  const columns = table.getAllLeafColumns();
  const filterable = columns.filter((column) => column.getCanFilter());
  const hideable = columns.filter((column) => column.getCanHide());
  const visibleCount = table.getVisibleLeafColumns().length;
  const filterCount = table.getState().columnFilters.length;

  useEffect(() => {
    if (input === search) return;
    const timer = setTimeout(() => onSearch(input), 300);
    return () => clearTimeout(timer);
  }, [input, search, onSearch]);

  async function exportData(format: "csv" | "json" | "xlsx") {
    try {
      setError("");
      const exported = table.getVisibleLeafColumns().filter((column) => column.accessorFn)
        .map((column) => ({ id: column.id, label: labelFor(column) }));
      const rows = table.getPrePaginationRowModel().rows.map((row) =>
        Object.fromEntries(exported.map((column) => [column.id, row.getValue(column.id)])));
      if (format === "csv") await exportToCSV(rows, filename, exported);
      else if (format === "json") {
        const labels = exported.map((column) => column.label);
        const jsonRows = rows.map((row) => Object.fromEntries(exported.map((column, index) => {
          const key = labels.indexOf(column.label) === index ? column.label : column.id;
          const value = row[column.id];
          return [key, value == null ? "" : typeof value === "object" ? JSON.stringify(value) : String(value)];
        })));
        await exportToJSON(jsonRows, filename);
      } else await exportToXLSX(rows, exported, filename);
    } catch { setError("Ekspor gagal. Silakan coba lagi."); }
  }

  return <>
    <div className={styles.toolbar}>
      <div className={styles.search}>
        <Search size={16} aria-hidden="true" />
        <Input type="search" aria-label="Cari semua data" placeholder={searchPlaceholder} value={input}
          onChange={(event) => setInput(event.target.value)} />
      </div>
      <div className={styles.tools}>
        {filterable.length > 0 && <Popover.Root>
          <Popover.Trigger type="button" className={styles.action} aria-label="Filter kolom">
            <ListFilter size={16} aria-hidden="true" /><span className={styles.toolLabel}>Filter</span>
            {filterCount > 0 && <span className={styles.activeCount} aria-label={`${filterCount} filter aktif`}>{filterCount}</span>}
          </Popover.Trigger>
          <Popover.Portal>
            <Popover.Content className={`${styles.menu} ${styles.filters}`} align="end" sideOffset={5} aria-label="Filter kolom">
              {filterable.map((column) => {
                const value = String(column.getFilterValue() ?? "");
                const options = column.columnDef.meta?.filterOptions;
                const label = labelFor(column);
                const change = (next: string) => column.setFilterValue(next || undefined);
                return <label key={column.id}>
                  {label}
                  {options ? <NativeSelect value={value} onChange={(event) => change(event.target.value)}>
                    <option value="">Semua</option>
                    {options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
                  </NativeSelect> : <Input value={value} placeholder={`Filter ${label.toLocaleLowerCase("id-ID")}`}
                    onChange={(event) => change(event.target.value)} />}
                </label>;
              })}
              {filterCount > 0 && <Button variant="outline" type="button" className={styles.action} onClick={() => table.resetColumnFilters(true)}>
                Hapus filter
              </Button>}
            </Popover.Content>
          </Popover.Portal>
        </Popover.Root>}

        {hideable.length > 0 && <Dropdown.Root>
          <Dropdown.Trigger className={styles.action} aria-label="Kolom">
            <Columns3 size={16} aria-hidden="true" /><span className={styles.toolLabel}>Kolom</span>
          </Dropdown.Trigger>
          <Dropdown.Portal><Dropdown.Content className={styles.menu} align="end" sideOffset={5}>
            {hideable.map((column) => (
              <Dropdown.CheckboxItem key={column.id} className={styles.menuItem} checked={column.getIsVisible()}
                disabled={column.getIsVisible() && visibleCount === 1} onCheckedChange={(visible) => column.toggleVisibility(visible)}
                onSelect={(event) => event.preventDefault()}>
                <span aria-hidden="true">{column.getIsVisible() ? "✓" : ""}</span>{labelFor(column)}
              </Dropdown.CheckboxItem>
            ))}
          </Dropdown.Content></Dropdown.Portal>
        </Dropdown.Root>}

        {canExport && <Dropdown.Root>
          <Dropdown.Trigger className={styles.action} aria-label="Export Data">
            <Download size={16} aria-hidden="true" /><span className={styles.toolLabel}>Ekspor</span>
          </Dropdown.Trigger>
          <Dropdown.Portal><Dropdown.Content className={styles.menu} align="end" sideOffset={5}>
            {(["csv", "json", "xlsx"] as const).map((format) => (
              <Dropdown.Item key={format} className={styles.menuItem} onSelect={() => { void exportData(format); }}>
                {format.toUpperCase()}
              </Dropdown.Item>
            ))}
          </Dropdown.Content></Dropdown.Portal>
        </Dropdown.Root>}
        {actions}
      </div>
    </div>
    {serverSide && canExport && <p className={styles.hint}>Ekspor memuat baris pada halaman ini.</p>}
    {error && <div role="alert" className="error">{error}</div>}
  </>;
}

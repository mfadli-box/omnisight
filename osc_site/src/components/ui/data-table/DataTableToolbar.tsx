"use client";
import { useEffect, useState } from "react";
import type { Table } from "@tanstack/react-table";
import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { ChevronDown, Columns3, Download } from "lucide-react";
import { exportToCSV, exportToJSON, exportToXLSX } from "./exportUtils";

export function DataTableToolbar<T>({ table, filename, search, onSearch, serverSide, canExport }: { table: Table<T>; filename: string; search: string; onSearch: (value: string) => void; serverSide: boolean; canExport: boolean }) {
  const [input, setInput] = useState(search);
  const [error, setError] = useState("");
  useEffect(() => {
    if (input === search) return;
    const timer = setTimeout(() => onSearch(input), 300);
    return () => clearTimeout(timer);
  }, [input, search, onSearch]);
  async function exportData(format: "csv" | "json" | "xlsx") {
    try {
      setError("");
      const columns = table.getVisibleLeafColumns().filter((column) => column.accessorFn).map((column) => ({ id: column.id, label: typeof column.columnDef.header === "string" ? column.columnDef.header : column.id }));
      const rows = table.getPrePaginationRowModel().rows.map((row) => Object.fromEntries(columns.map((column) => [column.id, row.getValue(column.id)])));
      if (format === "csv") await exportToCSV(rows, filename, columns);
      else if (format === "json") {
        const labels = columns.map((column) => column.label);
        const jsonRows = rows.map((row) => Object.fromEntries(columns.map((column, index) => {
          const key = labels.indexOf(column.label) === index ? column.label : column.id;
          const value = row[column.id];
          return [key, value == null ? "" : typeof value === "object" ? JSON.stringify(value) : String(value)];
        })));
        await exportToJSON(jsonRows, filename);
      }
      else await exportToXLSX(rows, columns, filename);
    } catch { setError("Ekspor gagal. Silakan coba lagi."); }
  }
  return <><div className="table-tools"><input aria-label="Cari semua data" placeholder="Cari data…" value={input} onChange={(event) => setInput(event.target.value)} /><div className="table-toolbar-actions">
    <Dropdown.Root><Dropdown.Trigger className="table-action"><Columns3 size={16} /> Kolom <ChevronDown size={14} /></Dropdown.Trigger><Dropdown.Portal><Dropdown.Content className="header-menu" align="end" sideOffset={5}>
      {table.getAllLeafColumns().filter((column) => column.getCanHide()).map((column) => <Dropdown.CheckboxItem key={column.id} className="header-menu-item" checked={column.getIsVisible()} onCheckedChange={(visible) => column.toggleVisibility(visible)} onSelect={(event) => event.preventDefault()}><span aria-hidden="true">{column.getIsVisible() ? "✓" : "　"}</span>{typeof column.columnDef.header === "string" ? column.columnDef.header : column.id}</Dropdown.CheckboxItem>)}
    </Dropdown.Content></Dropdown.Portal></Dropdown.Root>
    {canExport && <Dropdown.Root><Dropdown.Trigger className="table-action"><Download size={16} /> Export Data <ChevronDown size={14} /></Dropdown.Trigger><Dropdown.Portal><Dropdown.Content className="header-menu" align="end" sideOffset={5}>
      {(["csv", "json", "xlsx"] as const).map((format) => <Dropdown.Item key={format} className="header-menu-item" onSelect={() => { void exportData(format); }}>{format.toUpperCase()}</Dropdown.Item>)}
    </Dropdown.Content></Dropdown.Portal></Dropdown.Root>}</div></div>
    {serverSide && canExport && <p className="table-export-hint">Ekspor memuat baris pada halaman ini.</p>}
    {error && <div role="alert" className="error">{error}</div>}
  </>;
}

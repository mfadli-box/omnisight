"use client";
import type { Table } from "@tanstack/react-table";
import { ChevronsLeft, ChevronLeft, ChevronRight, ChevronsRight } from "lucide-react";

export function DataTablePagination<T>({ table, total }: { table: Table<T>; total: number }) {
  const { pageIndex, pageSize } = table.getState().pagination;
  const pageCount = table.getPageCount();
  const start = total ? pageIndex * pageSize + 1 : 0;
  const end = Math.min((pageIndex + 1) * pageSize, total);
  return <div className="pagination"><span>{start}–{end} dari {total} data</span><div>
    <label>Baris per halaman <select aria-label="Baris per halaman" value={pageSize} onChange={(event) => table.setPageSize(Number(event.target.value))}>{[10, 25, 50, 100].map((size) => <option key={size} value={size}>{size}</option>)}</select></label>
    <button aria-label="Halaman pertama" onClick={() => table.firstPage()} disabled={!table.getCanPreviousPage()}><ChevronsLeft size={16} /></button>
    <button aria-label="Halaman sebelumnya" onClick={() => table.previousPage()} disabled={!table.getCanPreviousPage()}><ChevronLeft size={16} /></button>
    <span>Halaman {pageCount ? pageIndex + 1 : 0} dari {pageCount}</span>
    <button aria-label="Halaman berikutnya" onClick={() => table.nextPage()} disabled={!table.getCanNextPage()}><ChevronRight size={16} /></button>
    <button aria-label="Halaman terakhir" onClick={() => table.lastPage()} disabled={!table.getCanNextPage()}><ChevronsRight size={16} /></button>
  </div></div>;
}

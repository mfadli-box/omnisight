"use client";

import type { Table } from "@tanstack/react-table";
import { ChevronsLeft, ChevronLeft, ChevronRight, ChevronsRight } from "lucide-react";
import styles from "./data-table.module.css";

const pageSizes = [10, 25, 50, 100];

export function DataTablePagination<T>({ table, total }: { table: Table<T>; total: number }) {
  const { pageIndex, pageSize } = table.getState().pagination;
  const pageCount = table.getPageCount();
  const start = total ? Math.min(pageIndex * pageSize + 1, total) : 0;
  const end = Math.min((pageIndex + 1) * pageSize, total);
  return (
    <div className={styles.footer}>
      <span>{pageCount > 1 ? `${start}–${end} dari ${total} data` : `${total} data`}</span>
      {(total > pageSizes[0] || pageCount > 1) && <div className={styles.pageControls}>
        <label>Baris per halaman <select value={pageSize} onChange={(event) => table.setPageSize(Number(event.target.value))}>
          {pageSizes.map((size) => <option key={size} value={size}>{size}</option>)}
        </select></label>
        {pageCount > 1 && <nav className={styles.pageButtons} aria-label="Paginasi tabel">
          <button className={styles.action} type="button" aria-label="Halaman pertama" onClick={() => table.firstPage()}
            disabled={!table.getCanPreviousPage()}><ChevronsLeft size={15} aria-hidden="true" /></button>
          <button className={styles.action} type="button" aria-label="Halaman sebelumnya" onClick={() => table.previousPage()}
            disabled={!table.getCanPreviousPage()}><ChevronLeft size={15} aria-hidden="true" /></button>
          <span>Halaman {pageIndex + 1} dari {pageCount}</span>
          <button className={styles.action} type="button" aria-label="Halaman berikutnya" onClick={() => table.nextPage()}
            disabled={!table.getCanNextPage()}><ChevronRight size={15} aria-hidden="true" /></button>
          <button className={styles.action} type="button" aria-label="Halaman terakhir" onClick={() => table.lastPage()}
            disabled={!table.getCanNextPage()}><ChevronsRight size={15} aria-hidden="true" /></button>
        </nav>}
      </div>}
    </div>
  );
}

import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import styles from "./data-table.module.css";

export function TableFrame({ children, className, tableClassName, label }: {
  children: ReactNode;
  className?: string;
  tableClassName?: string;
  label?: string;
}) {
  return (
    <div className={cn(styles.frame, className)} role="region" tabIndex={0} aria-label={label ?? "Area tabel"}>
      <table className={cn(styles.grid, tableClassName)} aria-label={label}>{children}</table>
    </div>
  );
}

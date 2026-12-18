import { CellText } from "@/components/ui/data-table/CellText";
import type { ColumnDef } from "@tanstack/react-table";
import { Badge } from "@/components/ui/badge";
import { Card } from "@/components/ui/card";
import { DataTable } from "@/components/ui/data-table/DataTable";
import type { Edc } from "@/features/cmdb/schema";
import styles from "../stores.module.css";

const columns: ColumnDef<Edc>[] = [
  { accessorKey: "bank_name", header: "Bank" },
  { accessorKey: "edc_model", header: "Model terminal" },
  { accessorKey: "connection_type", header: "Koneksi", cell: ({ row }) => <Badge className={styles.neutral}><CellText>{row.original.connection_type}</CellText></Badge> },
  { accessorKey: "connected_to", header: "Kasir" },
  { accessorKey: "mid", header: "MID" },
  { accessorKey: "tid", header: "TID" },
];

export function EdcTab({ rows, code, canExport }: { rows: Edc[]; code: string; canExport: boolean }) {
  return <Card className={styles.tableCard}>
    <DataTable columns={columns} data={rows} filename={`${code}-edc`} canExport={canExport} emptyMessage="Belum ada terminal EDC." />
  </Card>;
}

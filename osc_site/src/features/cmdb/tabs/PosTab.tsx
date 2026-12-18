import { CellText } from "@/components/ui/data-table/CellText";
import type { ColumnDef } from "@tanstack/react-table";
import { Card } from "@/components/ui/card";
import { DataTable } from "@/components/ui/data-table/DataTable";
import type { Pos } from "@/features/cmdb/schema";
import styles from "../stores.module.css";

const columns: ColumnDef<Pos>[] = [
  { accessorKey: "pos_type", header: "Unit POS", cell: ({ row }) => <code><CellText>{row.original.pos_type}</CellText></code> },
  { accessorKey: "hardware_model", header: "Model perangkat" },
  { accessorKey: "ram_capacity", header: "RAM" },
  { accessorKey: "printer_model", header: "Printer" },
  { accessorKey: "release_year", header: "Tahun", filterFn: "includesString" },
];

export function PosTab({ rows, code, canExport }: { rows: Pos[]; code: string; canExport: boolean }) {
  return <Card className={styles.tableCard}>
    <DataTable columns={columns} data={rows} filename={`${code}-pos`} canExport={canExport} emptyMessage="Belum ada mesin kasir." />
  </Card>;
}

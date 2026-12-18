import { CellText } from "@/components/ui/data-table/CellText";
import type { ColumnDef } from "@tanstack/react-table";
import { Monitor, TvMinimal } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Card } from "@/components/ui/card";
import { DataTable } from "@/components/ui/data-table/DataTable";
import type { Digisign } from "@/features/cmdb/schema";
import { StoreFacts } from "../StoreUI";
import styles from "../stores.module.css";

const columns: ColumnDef<Digisign["tv_units"][number]>[] = [
  { accessorKey: "brand", header: "Merek" },
  { accessorKey: "serial_number", header: "Nomor seri", cell: ({ row }) => <code><CellText>{row.original.serial_number}</CellText></code> },
];

export function DigisignTab({ data, code, canExport }: { data: Digisign | null; code: string; canExport: boolean }) {
  if (!data) return <Card className={styles.emptyCard}><p>Data Digisign tidak tersedia untuk toko ini.</p></Card>;
  return <div className={styles.workspace}>
    <Card className={styles.factsCard}>
      <h2><Monitor size={18} aria-hidden="true" /> Mini PC</h2>
      <StoreFacts entries={[["Model", data.pc_model], ["Nomor seri", data.pc_serial_number],
        ["Disewa", <Badge key="rented" className={styles.neutral}>{data.is_rented ? "Ya" : "Tidak"}</Badge>], ["Jumlah TV", data.tv_count]]} />
    </Card>
    <Card className={styles.tableCard}>
      <h2 className={styles.cardTitle}><TvMinimal size={18} aria-hidden="true" /> Unit TV</h2>
      <DataTable columns={columns} data={data.tv_units} filename={`${code}-digisign`} canExport={canExport} emptyMessage="Belum ada unit TV." />
    </Card>
  </div>;
}

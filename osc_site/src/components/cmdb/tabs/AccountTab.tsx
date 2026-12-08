import type { ColumnDef } from "@tanstack/react-table";
import { LockKeyhole } from "lucide-react";
import { Card } from "@/components/ui/card";
import { DataTable } from "@/components/ui/data-table/DataTable";
import type { MerchantAccount } from "@/lib/validations/cmdb";
import styles from "../stores.module.css";

const labels = { SHOPEE_FOOD: "Shopee Food", GMAIL: "Gmail", GRAB_MERCHANT: "Grab Merchant", GOBIZ: "GoBiz" };
const columns: ColumnDef<MerchantAccount>[] = [
  { id: "account_type", header: "Layanan", accessorFn: (account) => labels[account.account_type] },
  { accessorKey: "username", header: "Username" },
  { accessorKey: "phone_number", header: "Nomor telepon" },
  { accessorKey: "sid", header: "SID" },
  { accessorKey: "mid", header: "MID" },
  { accessorKey: "merchant_uuid", header: "Merchant UUID", cell: ({ row }) => <code>{row.original.merchant_uuid ?? "—"}</code> },
];

export function AccountTab({ rows, code, canExport }: { rows: MerchantAccount[]; code: string; canExport: boolean }) {
  return <Card className={styles.tableCard}>
    <p className={styles.lockNote}><LockKeyhole size={16} aria-hidden="true" /> Kata sandi tidak tersedia di halaman ini.</p>
    <DataTable columns={columns} data={rows} filename={`${code}-akun`} canExport={canExport} emptyMessage="Belum ada akun merchant." />
  </Card>;
}

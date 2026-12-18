import { Button } from "@/components/ui/button";
import type { ReactNode } from "react";
import { CircleAlert, Check, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import type { StoreStatus } from "@/features/cmdb/schema";
import styles from "./stores.module.css";

const statusClass = { ONLINE: styles.online, OFFLINE: styles.offline, MAINTENANCE: styles.maintenance };

export function StatusBadge({ status }: { status: StoreStatus }) {
  return <Badge className={`${styles.status} ${statusClass[status]}`}>{status}</Badge>;
}

export function StoreSkeleton({ message }: { message: string }) {
  return <div className={styles.skeleton} role="status" aria-label={message}>
    {[0, 1, 2, 3].map((row) => <span key={row} aria-hidden="true" />)}
  </div>;
}

export function StoreToast({ message, error = false, children }: { message: string; error?: boolean; children: ReactNode }) {
  return <div className={`${styles.toast} ${error ? styles.toastError : ""}`}>
    {error ? <CircleAlert size={18} aria-hidden="true" /> : <Check size={18} aria-hidden="true" />}
    <p role={error ? "alert" : "status"}>{message}</p>
    {children}
  </div>;
}

export function DismissToast({ onDismiss }: { onDismiss: () => void }) {
  return <Button variant="ghost" size="icon" onClick={onDismiss} aria-label="Tutup notifikasi"><X size={16} /></Button>;
}

export function StoreFacts({ entries }: { entries: readonly (readonly [string, ReactNode])[] }) {
  return <dl className={styles.facts}>{entries.map(([label, value]) => <div key={label}>
    <dt>{label}</dt><dd>{value ?? "—"}</dd>
  </div>)}</dl>;
}

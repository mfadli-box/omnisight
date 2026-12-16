import { Badge } from "@/components/ui/badge";

export type UpstreamStatus = "online" | "offline" | "degraded" | "unknown";

const variants: Record<UpstreamStatus, { label: string; className: string }> = {
  online: { label: "Online", className: "bg-emerald-100 text-emerald-900 dark:bg-emerald-950 dark:text-emerald-100" },
  offline: { label: "Offline", className: "bg-red-100 text-red-900 dark:bg-red-950 dark:text-red-100" },
  degraded: { label: "Terdegradasi", className: "bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-100" },
  unknown: { label: "Belum terukur", className: "bg-[var(--bg)] text-[var(--muted)]" },
};

export function UpstreamStatusBadge({ status = "unknown" }: { status?: UpstreamStatus }) {
  const { label, className } = variants[status];
  return <Badge className={className}>{label}</Badge>;
}

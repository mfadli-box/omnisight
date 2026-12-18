"use client";

import { CellText } from "@/components/ui/data-table/CellText";
import type { ColumnDef } from "@tanstack/react-table";
import { Pencil, ShieldCheck, Trash2 } from "lucide-react";
import { StatusBadge } from "@/features/settings/SettingsUi";
import { Badge } from "@/components/ui/badge";
import { DataTable } from "@/components/ui/data-table/DataTable";
import type { ProxyHost } from "@/features/gateway/nginx-schema";
import { UpstreamStatusBadge } from "./UpstreamStatusBadge";

export type HostTab = "hosts" | "certificates" | "upstreams";

export function ProxyHostTable({ hosts, tab, edit, ssl, remove }: {
  hosts: ProxyHost[];
  tab: HostTab;
  edit: (host: ProxyHost) => void;
  ssl: (host: ProxyHost) => void;
  remove: (host: ProxyHost) => void;
}) {
  const domain: ColumnDef<ProxyHost> = { accessorKey: "domain_name", header: "Domain" };
  const upstream: ColumnDef<ProxyHost> = {
    accessorKey: "upstream_url", header: "Upstream utama",
    cell: ({ row }) => <span className="font-mono text-xs"><CellText>{row.original.upstream_url}</CellText></span>,
  };
  const sslStatus: ColumnDef<ProxyHost> = {
    id: "ssl",
    accessorFn: (host) => host.ssl_enabled ? "TLS aktif" : host.ssl_cert_path ? "TLS nonaktif" : "Belum terbit",
    header: "SSL",
    cell: ({ getValue }) => <Badge className="border border-[var(--border)]">{getValue<string>()}</Badge>,
  };
  const health: ColumnDef<ProxyHost> = {
    id: "upstream-status", header: "Kesehatan upstream", cell: () => <UpstreamStatusBadge />,
  };
  const actions: ColumnDef<ProxyHost> = {
    id: "actions", header: "Aksi", enableHiding: false,
    cell: ({ row: { original: host } }) => <div className="flex gap-2">
      {tab !== "certificates" && <button type="button" className="table-action" onClick={() => edit(host)} aria-label={`Edit ${host.domain_name}`}><Pencil size={15} />Edit</button>}
      {tab !== "upstreams" && <button type="button" className="table-action" onClick={() => ssl(host)} aria-label={`Kelola SSL ${host.domain_name}`}><ShieldCheck size={15} />SSL</button>}
      {tab === "hosts" && <button type="button" className="table-action" onClick={() => remove(host)} aria-label={`Hapus ${host.domain_name}`}><Trash2 size={15} />Hapus</button>}
    </div>,
  };
  const columns: ColumnDef<ProxyHost>[] = tab === "hosts" ? [
    domain, upstream, sslStatus, health,
    { id: "active", accessorFn: (host) => host.is_active ? "Aktif" : "Inaktif", header: "Host", cell: ({ row }) => <StatusBadge active={row.original.is_active} /> },
    actions,
  ] : tab === "certificates" ? [
    domain, sslStatus,
    { accessorKey: "ssl_cert_path", header: "Berkas sertifikat", cell: ({ row }) => <span className="text-xs"><CellText>{row.original.ssl_cert_path ?? "—"}</CellText></span> },
    actions,
  ] : [
    domain, upstream,
    { id: "pool", accessorFn: (host) => host.upstreams.join("\n"), header: "Upstream cadangan",
      cell: ({ row }) => row.original.upstreams.length
        ? <span className="font-mono text-xs"><CellText>{row.original.upstreams.join(" · ")}</CellText></span>
        : "—" },
    health, actions,
  ];
  return <DataTable columns={columns} data={hosts} filename={`nginx-${tab}`} canExport={false} emptyMessage="Tidak ada proxy host pada daftar ini." />;
}

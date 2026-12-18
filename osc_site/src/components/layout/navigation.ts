import {
  Activity, BellRing, Building2, ClipboardCheck, Database, KeyRound, MapPin, Network, Ticket, Users, Waypoints,
} from "lucide-react";

export const navigation = [
  { label: "Sistem", items: [
    { name: "Perusahaan", icon: Building2, href: "/settings/companies", codes: ["SM00"] },
    { name: "Area", icon: MapPin, href: "/settings/areas", codes: ["SM00"] },
    { name: "Pengguna", icon: Users, href: "/settings/users", codes: ["SM01"] },
    { name: "Peran dan Izin", icon: ClipboardCheck, href: "/settings/roles", codes: ["SM02"] },
    { name: "Audit Trail", icon: ClipboardCheck, href: "/settings/audit-trail", codes: ["SM03"] },
  ]},
  { label: "Infrastruktur", items: [
    { name: "MCP Gateway", icon: Waypoints, href: "/gateway/mcp", codes: ["GW01"] },
    { name: "Reverse Proxy", icon: Network, href: "/gateway/nginx", codes: ["NM01"] },
    { name: "Telemetri", icon: Activity, href: "/telemetry", codes: ["MS01"] },
    { name: "Uptime", icon: Activity, href: "/monitoring/uptime", codes: ["MS02"] },
    { name: "Peringatan dan Insiden", icon: BellRing, href: "/monitoring/alerts", codes: ["MS03"] },
    { name: "Aset Toko", icon: Database, href: "/cmdb/stores", codes: ["AM05", "CMDB02"] },
    { name: "Sesi PAM", icon: KeyRound, href: "/pam/sessions", codes: ["PM01"] },
  ]},
  { label: "Operasional", items: [
    { name: "Dokumen", icon: ClipboardCheck, href: "/dms/repository", codes: ["DM01"] },
    { name: "Biaya dan Anggaran", icon: Database, href: "/financial/budget", codes: ["FB01"] },
    { name: "Laporan", icon: ClipboardCheck, href: "/reports", codes: ["RP01"] },
    { name: "Tiket", icon: Ticket, href: "/tickets", codes: ["TC01"] },
  ]},
];

export function pageFor(path: string) {
  return navigation.flatMap((group) => group.items)
    .find((item) => path === item.href || path.startsWith(item.href + "/"));
}

export function visibleNavigation(sections: string[]) {
  return navigation.map(({ label, items }) => ({
    label, items: items.filter(({ codes }) => codes.some((code) => sections.includes(code))),
  })).filter(({ items }) => items.length > 0);
}

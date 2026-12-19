"use client";

import { use, useEffect, useState } from "react";
import { Card } from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import { apiClient } from "@/lib/api-client";

type Status = { name: string; status: "UP" | "DOWN" | "UNKNOWN" };

function StatusCard({ slug }: { slug: string }) {
  const [data, setData] = useState<Status | null>();
  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function load() {
      const result = await apiClient<Status>("monitoring/status-page/" + encodeURIComponent(slug),
        { signal: controller.signal }).catch(() => null);
      if (controller.signal.aborted) return;
      setData(result);
      timer = setTimeout(load, 30000);
    }
    void load();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [slug]);
  return <Card className="space-y-4 p-6" aria-live="polite">
    <header className="studio-section-heading studio-dashboard-heading"><h1 className="normal-case">{data?.name ?? "Status Layanan"}</h1></header>
    {data === undefined ? <p>Memuat status…</p> : !data ? <p role="alert">Status layanan saat ini tidak tersedia.</p> :
      <Badge className={data.status === "UP" ? "bg-green-500/15" : data.status === "DOWN" ? "bg-red-500/15" : "bg-gray-500/15"}>
        {data.status === "UNKNOWN" ? "Status belum diketahui" : data.status}
      </Badge>}
    <p className="text-sm">Diperbarui setiap 30 detik</p>
  </Card>;
}

export default function PublicStatus({ params }: { params: Promise<{ slug: string }> }) {
  const { slug } = use(params);
  return <main className="mx-auto max-w-2xl p-6 sm:p-12"><StatusCard key={slug} slug={slug} /></main>;
}

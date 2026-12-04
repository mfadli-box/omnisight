import type { UptimeTarget } from "@/validations/uptime.schema";

const number = new Intl.NumberFormat("id-ID", { maximumFractionDigits: 2 });
export function targetName(target: UptimeTarget) {
  return target.target_name.replace(/[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}/gi, "[referensi]");
}

function History({ buckets, title }: { buckets: UptimeTarget["last_24h"]; title: string }) {
  const total = buckets.reduce((sum, item) => sum + item.checks, 0);
  const successful = buckets.reduce((sum, item) => sum + item.successful, 0);
  const peak = Math.max(0, ...buckets.map(item => item.avg_latency_ms ?? 0));
  return <section className="space-y-1">
    <div className="flex justify-between gap-2 text-sm"><h3>{title}</h3>
      <strong>{total ? number.format(successful * 100 / total) + "%" : "Belum ada probe"}</strong></div>
    {total > 0 && <figure>
      <div className="flex h-10 items-end gap-px" role="img"
        aria-label={`Latensi rata-rata per interval, maksimum ${number.format(peak)} ms. ${successful} dari ${total} probe berhasil.`}>
        {buckets.map((item, index) => {
          const color = !item.checks ? "bg-slate-300" : item.successful === item.checks ? "bg-emerald-600" : "bg-red-600";
          const latency = item.avg_latency_ms === null ? "Latensi belum tersedia" : number.format(item.avg_latency_ms) + " ms";
          return <span key={index} className={`flex-1 rounded-t-sm ${color}`}
            title={`Interval ${index + 1} · ${item.successful}/${item.checks} berhasil · ${latency}`}
            style={{ height: Math.max(8, (item.avg_latency_ms ?? 0) / (peak || 1) * 100) + "%" }} />;
        })}
      </div>
      <figcaption className="text-xs">Latensi rata-rata · {successful}/{total} probe berhasil</figcaption>
    </figure>}
  </section>;
}

export function TargetCard({ target }: { target: UptimeTarget }) {
  const { is_up: up, http_status_code: code } = target;
  const status = up === null ? "Belum diperiksa" : up ? (code === 200 ? "200 OK" : "Tersedia") : "Gagal";
  const color = up === null ? "bg-slate-100 text-slate-800" : up ? "bg-emerald-100 text-emerald-900" : "bg-red-100 text-red-900";
  return <article className="panel space-y-4">
    <header className="flex flex-wrap items-start justify-between gap-2">
      <div><p className="text-xs">{target.target_type}</p><h2 className="break-words font-semibold">{targetName(target)}</h2></div>
      <span className={`rounded-full px-2 py-1 text-xs font-semibold ${color}`}>
        {status}{code !== null && up !== null && !(up && code === 200) && ` · HTTP ${code}`}
      </span>
    </header>
    <History buckets={target.last_24h} title="24 jam terakhir" />
    <History buckets={target.last_30d} title="30 hari terakhir" />
    {target.last_check_at && <p className="text-xs">Probe terakhir · <time dateTime={target.last_check_at}>
      {new Date(target.last_check_at).toLocaleString("id-ID")}</time></p>}
  </article>;
}

export function CertificateWarning({ targets }: { targets: UptimeTarget[] }) {
  const certificates = targets.flatMap(target =>
    target.target_type === "HTTPS" && target.ssl_days_remaining !== null && target.ssl_days_remaining < 30
      ? [{ target, days: target.ssl_days_remaining }] : []).sort((a, b) => a.days - b.days);
  if (!certificates.length) return null;
  return <aside role="alert" className="rounded-md border border-amber-400 bg-amber-50 p-4 text-amber-950">
      <h2 className="font-semibold">Peringatan masa berlaku sertifikat SSL</h2>
      <ul>{certificates.map(({ target, days }) => <li key={target.target_id}>
        {targetName(target)} · {days < 0 ? "Sudah kedaluwarsa" : days === 0 ? "Kedaluwarsa hari ini" : `Tersisa ${days} hari`}
      </li>)}</ul>
    </aside>;
}

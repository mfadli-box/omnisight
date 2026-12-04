import type { StackService } from "@/validations/stacks.schema";

function condition({ state, status }: StackService) {
  if (["exited", "created", "dead"].includes(state ?? "")) return "STOPPED";
  if (state !== "running" || /unhealthy|starting/i.test(status ?? "")) return "DEGRADED";
  return /\bhealthy\b/i.test(status ?? "") ? "HEALTHY" : "RUNNING";
}

const colors = {
  HEALTHY: "bg-green-100 text-green-900", RUNNING: "bg-blue-100 text-blue-900",
  DEGRADED: "bg-amber-100 text-amber-900", STOPPED: "bg-slate-100 text-slate-800",
};

export default function StackStatusGrid({ services }: { services: StackService[] }) {
  if (!services.length) return <p>Belum ada container pada stack ini.</p>;
  return <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{services.map((service, index) => {
    const status = condition(service);
    return <li key={index} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border p-4">
      <strong className="break-all">{service.service}</strong>
      <span className={`rounded-md px-2 py-1 text-xs font-semibold ${colors[status]}`}>{status}</span>
    </li>;
  })}</ul>;
}

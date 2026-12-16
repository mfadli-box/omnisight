"use client";
import Link from "next/link";
import { label, sla, statuses, type Ticket } from "./types";

export function TicketKanbanBoard({ tickets, names, move, busy }: {tickets:Ticket[]; names:Record<string,string>; move:(ticket:Ticket,status:string)=>void; busy:boolean}) {
  return <div className="grid gap-4 lg:grid-cols-4">{statuses.map((status,index) => {
    const rows = tickets.filter(t => t.status === status);
    return <section key={status} className="min-h-48 rounded-xl border bg-slate-50 p-3 dark:bg-slate-900" onDragOver={e => e.preventDefault()} onDrop={e => {e.preventDefault(); const ticket = tickets.find(t => t.ticket_id === e.dataTransfer.getData("text/plain")); if (ticket && statuses[index-1] === ticket.status && !busy) move(ticket,status);}}>
      <h2 className="mb-3 flex justify-between font-semibold">{label(status)} <span className="text-slate-500">{rows.length}</span></h2>
      <div className="space-y-3">{rows.map(ticket => <article key={ticket.ticket_id} draggable={!busy && status !== "CLOSED"} onDragStart={e => e.dataTransfer.setData("text/plain",ticket.ticket_id)} className="rounded-lg border bg-white p-4 shadow-sm dark:bg-slate-800">
        <Link className="text-sm font-semibold text-blue-700 underline" href={`/tickets/${ticket.ticket_id}`}>{ticket.ticket_number}</Link>
        <p className="my-2 font-medium">{ticket.title}</p>
        <div className="flex flex-wrap gap-2 text-xs"><span className="rounded-full bg-blue-100 px-2 py-1 text-blue-800">{ticket.priority}</span><span className={`rounded-full px-2 py-1 ${ticket.is_sla_breached || (Date.now() > Date.parse(ticket.resolution_due_at) && !["RESOLVED","CLOSED"].includes(status)) ? "bg-red-100 text-red-800" : "bg-emerald-100 text-emerald-800"}`}>{sla(ticket)}</span></div>
        <p className="mt-3 text-sm text-slate-500">Teknisi · {ticket.assignee_user_id ? names[ticket.assignee_user_id] ?? "Pengguna" : "Belum ditugaskan"}</p>
        {index < statuses.length-1 && <button disabled={busy} className="mt-3 text-sm text-blue-700 underline disabled:opacity-50" onClick={() => move(ticket,statuses[index+1])}>Pindah ke {label(statuses[index+1])}</button>}
      </article>)}</div>
    </section>;
  })}</div>;
}

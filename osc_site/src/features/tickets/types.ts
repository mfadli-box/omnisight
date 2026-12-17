export type Ticket = {
  ticket_id: string; ticket_number: string; title: string; description: string;
  category: string; priority: string; status: string; reporter_user_id: string;
  assignee_user_id: string | null; store_id: string | null; created_at: string;
  response_due_at: string; resolution_due_at: string; resolved_at: string | null;
  first_response_at: string | null; is_sla_breached: boolean;
};
export type TicketPage = { items: Ticket[]; total: number };
export const statuses = ["OPEN", "IN_PROGRESS", "RESOLVED", "CLOSED"] as const;
export function label(value: string) { return value.replaceAll("_", " "); }
export function sla(ticket: Ticket) {
  if (ticket.is_sla_breached) return "SLA Breached";
  if (ticket.status === "RESOLVED" || ticket.status === "CLOSED") return "Selesai";
  const mins = Math.ceil((Date.parse(ticket.resolution_due_at) - Date.now()) / 60000);
  if (mins <= 0) return "Melewati tenggat";
  return mins >= 60 ? `${Math.floor(mins / 60)}j ${mins % 60}m tersisa` : `${mins}m tersisa`;
}

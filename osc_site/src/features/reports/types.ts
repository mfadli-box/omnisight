export type ReportTemplate = {
  template_id: string;
  code: string;
  name: string;
  format_type: "PDF" | "XLSX";
  is_active: boolean;
};
export type ReportJob = {
  job_id: string;
  template_id: string;
  requested_by_user_id: string;
  status: "QUEUED" | "RUNNING" | "COMPLETED" | "FAILED";
  from_date: string;
  to_date: string;
  created_at: string;
  completed_at: string | null;
  error_message: string | null;
};
export type ReportPage = { items: ReportJob[]; total: number };
export type DailySummary = {
  summary_date: string;
  uptime_percentage: number | null;
  total_tickets_opened: number;
  total_tickets_resolved: number;
  total_security_events: number;
};
export type MonthlySummary = {
  summary_year: number;
  summary_month: number;
  digisign_rental_cost: string;
  total_depreciated_cost: string;
  sla_compliance_rate: number | null;
};

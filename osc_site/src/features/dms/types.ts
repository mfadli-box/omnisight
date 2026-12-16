export type Document = { doc_id: string; doc_number: string; title: string; category: string; status: string; current_version_id: string | null; owner_user_id: string; created_at: string };
export type History = { version_id: string; version_number: string; file_name: string; mime_type: string; change_log: string | null; created_at: string; approval: { status: string; comments: string | null; action_at: string; approver_user_id: string } | null };
export const categories = [["", "All"], ["SOP", "SOP"], ["WI", "Work Instruction"], ["POLICY", "Policy"], ["ISO", "Manual ISO"]] as const;

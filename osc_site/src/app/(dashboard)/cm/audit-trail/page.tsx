import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import AuditExplorer from "@/components/features/audit-trail/AuditExplorer";

export const metadata = { title: "Audit Trail | OmniSight" };

export default function AuditTrailPage() {
  if (!cookies().has("omnisight_session")) redirect("/login");
  return <AuditExplorer />;
}

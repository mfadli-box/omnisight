import { redirect } from "next/navigation";
import { AuditLogTable } from "@/components/settings/AuditLogTable";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";

export const metadata = { title: "Audit Trail | OmniSight" };

export default async function AuditTrailPage() {
  const session = await readSession();
  const company = companies().find((entry) => entry.id === session?.companyId);
  if (!session?.refreshToken || !company) redirect("/login?next=%2Fsettings%2Faudit-trail");
  return <AuditLogTable company={company} />;
}

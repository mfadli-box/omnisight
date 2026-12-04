import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import WorkLogDashboard from "@/components/features/work-log/WorkLogDashboard";

export const metadata = { title: "Directus Work Log | OmniSight" };

export default async function WorkLogPage() {
  if (!(await cookies()).has("omnisight_session")) redirect("/login");
  return <WorkLogDashboard />;
}

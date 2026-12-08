import { redirect } from "next/navigation";
import { RoleTable } from "@/components/roles/RoleTable";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";

export const metadata = { title: "Peran dan izin | OmniSight" };

export default async function RolesPage() {
  const session = await readSession();
  const company = companies().find((entry) => entry.id === session?.companyId);
  if (!session?.refreshToken || !company) redirect("/login?next=%2Fsettings%2Froles");
  return <RoleTable company={company} />;
}

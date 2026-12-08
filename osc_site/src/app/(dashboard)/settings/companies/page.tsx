import { redirect } from "next/navigation";
import { CompanyTable } from "@/components/settings/CompanyTable";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";

export const metadata = { title: "Manajemen Perusahaan | OmniSight" };

export default async function CompaniesPage() {
  const session = await readSession();
  const company = companies().find((entry) => entry.id === session?.companyId);
  if (!session?.refreshToken || !company) redirect("/login?next=%2Fsettings%2Fcompanies");
  return <CompanyTable company={company} />;
}

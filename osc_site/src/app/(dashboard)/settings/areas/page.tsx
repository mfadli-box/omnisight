import { redirect } from "next/navigation";
import { AreaTable } from "@/components/settings/AreaTable";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";

export const metadata = { title: "Manajemen Area | OmniSight" };

export default async function AreasPage() {
  const session = await readSession();
  const company = companies().find((entry) => entry.id === session?.companyId);
  if (!session?.refreshToken || !company) redirect("/login?next=%2Fsettings%2Fareas");
  return <AreaTable company={company} />;
}

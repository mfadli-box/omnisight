import { redirect } from "next/navigation";
import { UserTable } from "@/components/users/UserTable";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";

export const metadata = { title: "Manajemen pengguna | OmniSight" };

export default async function UsersPage() {
  const session = await readSession();
  const company = companies().find((entry) => entry.id === session?.companyId);
  if (!session?.refreshToken || !company) redirect("/login?next=%2Fsettings%2Fusers");
  return <UserTable company={company} />;
}

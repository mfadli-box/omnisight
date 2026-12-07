import { redirect } from "next/navigation";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";
import { AppShell } from "@/components/layout/app-shell";

export default async function Layout({ children }: { children: React.ReactNode }) {
  const session = await readSession();
  const available = companies();
  if (!session?.refreshToken || !available.some((company) => company.id === session.companyId)) redirect("/login");
  return <AppShell companies={available} initialCompany={session.companyId}>{children}</AppShell>;
}

import { redirect } from "next/navigation";
import { readSession } from "@/lib/session";
import { AppShell } from "@/components/layout/app-shell";

export default async function Layout({ children }: { children: React.ReactNode }) {
  const session = await readSession();
  if (!session?.refreshToken) redirect("/login");
  return <AppShell key={session.companyId} initialCompany={session.companyId}>{children}</AppShell>;
}
export const dynamic = "force-dynamic";

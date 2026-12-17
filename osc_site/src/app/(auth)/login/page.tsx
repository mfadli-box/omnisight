import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";
import { pageFor } from "@/components/layout/navigation";
import { LoginForm } from "@/features/auth/LoginForm";
import { AuthShell } from "@/components/layout/AuthShell";

export default async function LoginPage({ searchParams }: { searchParams: Promise<{ company?: string; next?: string }> }) {
  const { company, next } = await searchParams;
  const configured = companies();
  const session = await readSession();
  const available = new Map(configured.map((item) => [item.id, item]));
  if (session?.refreshToken && company) {
    const { baseUrl } = await import("@/lib/bff");
    try {
      const response = await fetch(baseUrl() + "/api/v1/protected/workspace", {
        headers: { Authorization: "Bearer " + session.accessToken, "X-Company-ID": session.companyId },
        cache: "no-store", redirect: "error", signal: AbortSignal.timeout(5000),
      });
      if (response.ok) {
        const workspace = await response.json();
        for (const membership of workspace.companies as ReturnType<typeof companies>) available.set(membership.id, membership);
      }
    } catch {
      // Kode perusahaan tetap dapat digunakan saat daftar keanggotaan tidak tersedia.
    }
  }
  const selected = company && available.has(company) ? company : "";
  const destination = typeof next === "string" ? pageFor(next)?.href ?? "/dashboard" : "/dashboard";
  return <AuthShell>
    <LoginForm companies={[...available.values()]} initialCompany={selected} destination={destination} />
  </AuthShell>;
}

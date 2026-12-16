import { redirect } from "next/navigation";
import { PlatformCompanies } from "@/features/platform/PlatformCompanies";
import { platformFetch } from "@/lib/platform";
import { PLATFORM_COOKIE, readSession } from "@/lib/session";

export default async function Page() {
  const session = await readSession(PLATFORM_COOKIE);
  if (!session?.accessToken) redirect("/platform/login");
  const response = await platformFetch("companies", session.accessToken).catch(() => null);
  if (response?.status === 401) redirect("/platform/login");
  if (!response?.ok) return <main className="content"><h1>Daftar perusahaan belum tersedia</h1><p>Coba muat ulang halaman.</p></main>;
  return <PlatformCompanies companies={await response.json()} />;
}

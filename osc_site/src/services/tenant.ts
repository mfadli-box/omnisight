import type { Scope } from "@/validations/shell.schema";

export function tenantFetch(path: string, scope: Scope | null, init: RequestInit = {}) {
  if (!path.startsWith("/api/proxy/") || new URL(path, window.location.origin).origin !== window.location.origin)
    throw new Error("Rute BFF tidak valid.");
  const headers = new Headers(init.headers);
  if (scope) headers.set("X-Company-ID", scope.company_id);
  if (scope?.area_id) headers.set("X-Area-ID", scope.area_id);
  return fetch(path, { ...init, headers, cache: "no-store", redirect: "error" });
}
export class ProfileUnavailable extends Error {}

export async function shellRequest(action: string, scope: Scope | null, init?: RequestInit) {
  const response = await tenantFetch("/api/proxy/shell/" + action, scope, init);
  if (response.status === 401) window.location.replace("/login");
  if (action === "me" && response.status === 404) throw new ProfileUnavailable();
  if (!response.ok) throw new Error("Layanan akun gagal merespons.");
  return response.json();
}

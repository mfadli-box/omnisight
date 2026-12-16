import "server-only";
import { baseUrl } from "@/lib/bff";

export type PlatformCompany = { company_id: string; code: string; name: string; is_active: boolean };

export function platformFetch(path: "login" | "companies" | "logout", token?: string, body?: object) {
  const headers = new Headers();
  if (token) headers.set("Authorization", "Bearer " + token);
  if (body) headers.set("Content-Type", "application/json");
  return fetch(baseUrl() + "/api/v1/platform/" + path, {
    method: body || path === "logout" ? "POST" : "GET",
    headers, body: body ? JSON.stringify(body) : undefined,
    redirect: "error", cache: "no-store", signal: AbortSignal.timeout(8000),
  });
}

"use client";

export class ApiError extends Error {
  constructor(public status: number, public code: string) { super(code); }
}

export async function apiClient<T>(path: string, init: RequestInit = {}): Promise<T> {
  const clean = path.replace(/^\/+/, "");
  if (!clean || clean.split(/[/?#]/).some((part) => part === ".." || part === ".") || /^[a-z]+:/i.test(clean)) throw new Error("invalid API path");
  const response = await fetch(`/api/proxy/${clean}`, { ...init, credentials: "same-origin", cache: "no-store" });
  if (!response.ok) {
    const body = await response.json().catch(() => ({}));
    throw new ApiError(response.status, typeof body.error === "string" ? body.error : "request_failed");
  }
  return response.status === 204 ? undefined as T : await response.json() as T;
}

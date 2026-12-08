"use client";

import { useEffect, useState } from "react";
import { apiClient } from "@/lib/api-client";

type Resource<T> = { key: string; data: T; error?: never } | { key: string; data?: never; error: unknown };

export function useSettingsResource<T>(companyId: string, path: string, parse: (data: unknown) => T) {
  const key = `${companyId}:${path}`;
  const [result, setResult] = useState<Resource<T>>();
  const [version, setVersion] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    apiClient<unknown>(path, { headers: { "X-Company-ID": companyId }, signal: controller.signal })
      .then((response) => parse(response))
      .then((data) => {
        if (!controller.signal.aborted) setResult({ key, data });
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted) setResult({ key, error });
      });
    return () => controller.abort();
  }, [companyId, key, path, parse, version]);

  const current = result?.key === key ? result : undefined;
  return {
    data: current?.data,
    latestData: result?.data,
    failed: !!current && "error" in current,
    error: current?.error,
    refresh: () => setVersion((previous) => previous + 1),
    update: (change: (previous: T) => T) => setResult((previous) =>
      previous?.key === key && previous.data !== undefined
        ? { key, data: change(previous.data) }
        : previous),
  };
}

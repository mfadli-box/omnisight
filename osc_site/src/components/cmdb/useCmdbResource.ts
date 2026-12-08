"use client";

import { useEffect, useState } from "react";
import { apiClient } from "@/lib/api-client";
import { cmdbError } from "@/lib/validations/cmdb";

type Result<T> = { key: string; data: T; error?: never } | { key: string; data?: never; error: string };

export function useCmdbResource<T>(company: string, path: string, parser: { parse: (value: unknown) => T }, revision: number) {
  const key = `${company}:${revision}:${path}`;
  const [result, setResult] = useState<Result<T>>();

  useEffect(() => {
    const controller = new AbortController();
    apiClient<unknown>(path, { signal: controller.signal, headers: { "X-Company-ID": company } })
      .then((value) => parser.parse(value))
      .then((data) => { if (!controller.signal.aborted) setResult({ key, data }); })
      .catch((error: unknown) => { if (!controller.signal.aborted) setResult({ key, error: cmdbError(error) }); });
    return () => controller.abort();
  }, [company, key, parser, path]);

  return result?.key === key ? result : undefined;
}

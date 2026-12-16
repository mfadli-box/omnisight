"use client";

import { createContext, useContext } from "react";
import type { Company } from "@/types/company";

export const WorkspaceCompany = createContext<Company | null>(null);

export function useWorkspaceCompany() {
  const company = useContext(WorkspaceCompany);
  if (!company) throw new Error("Workspace company unavailable");
  return company;
}

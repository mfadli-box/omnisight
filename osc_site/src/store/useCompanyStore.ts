"use client";

import { create } from "zustand";
import type { Company } from "@/types/company";

type CompanyState = {
  currentCompanyId: string | null;
  companies: Company[];
  isLoading: boolean;
  setCompanyId: (id: string) => void;
  setCompanies: (companies: Company[]) => void;
  setLoading: (loading: boolean) => void;
  setCompany: (id: string | null) => void;
};

export const useCompanyStore = create<CompanyState>((set) => ({
  currentCompanyId: null,
  companies: [],
  isLoading: false,
  setCompanyId: (currentCompanyId) => set({ currentCompanyId }),
  setCompanies: (companies) => set({ companies }),
  setLoading: (isLoading) => set({ isLoading }),
  setCompany: (currentCompanyId) => set({ currentCompanyId }),
}));

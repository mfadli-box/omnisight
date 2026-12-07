"use client";
import { create } from "zustand";
type CompanyState = { currentCompanyId: string | null; setCompany: (id: string | null) => void };
export const useCompany = create<CompanyState>((set) => ({
  currentCompanyId: null,
  setCompany: (currentCompanyId) => set({ currentCompanyId }),
}));

"use client";
import { Button } from "@/components/ui/button";
import { Moon, Sun } from "lucide-react";
import { useTheme } from "next-themes";

export function ThemeToggle() {
  const { resolvedTheme, setTheme } = useTheme();
  const dark = resolvedTheme === "dark";
  return <Button variant="ghost" className="icon-button studio-icon-button" type="button" aria-label="Ganti tema" title="Ganti tema"
    onClick={() => setTheme(dark ? "light" : "dark")}>
    <Moon className="dark:hidden" size={16} aria-hidden="true" />
    <Sun className="hidden dark:block" size={16} aria-hidden="true" />
  </Button>;
}

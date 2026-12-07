import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

export function Alert({ className, variant = "default", ...props }: ComponentProps<"div"> & { variant?: "default" | "warning" }) {
  return <div role="status" className={cn(variant === "warning" && "fallback-banner", className)} {...props} />;
}

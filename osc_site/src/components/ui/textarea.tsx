import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

export function Textarea({ className, ...props }: ComponentProps<"textarea">) {
  return <textarea data-slot="textarea" {...props} className={cn(
    "w-full rounded-md border border-[var(--border)] bg-[var(--surface)] p-2 text-sm aria-invalid:border-[var(--studio-destructive)]", className
  )} />;
}

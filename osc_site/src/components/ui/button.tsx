import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

type ButtonProps = ComponentProps<"button"> & {
  variant?: "default" | "outline" | "ghost" | "destructive";
  size?: "default" | "icon";
};

export function Button({ className, variant = "default", size = "default", type = "button", ...props }: ButtonProps) {
  return <button data-slot="button" data-variant={variant} data-size={size} type={type}
    className={cn("studio-button", className)} {...props} />;
}

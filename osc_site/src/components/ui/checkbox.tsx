"use client";

import type { ComponentProps } from "react";
import * as CheckboxPrimitive from "@radix-ui/react-checkbox";
import { Check, Minus } from "lucide-react";

export function Checkbox({ checked, ...props }: ComponentProps<typeof CheckboxPrimitive.Root>) {
  const Icon = checked === "indeterminate" ? Minus : Check;
  return <CheckboxPrimitive.Root data-slot="checkbox" checked={checked} {...props}>
    <CheckboxPrimitive.Indicator data-slot="checkbox-indicator">
      <Icon size={14} aria-hidden />
    </CheckboxPrimitive.Indicator>
  </CheckboxPrimitive.Root>;
}

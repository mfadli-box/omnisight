import type { ComponentProps } from "react";

export function Field(props: ComponentProps<"div">) {
  return <div role="group" data-slot="field" {...props} />;
}

export function FieldLabel(props: ComponentProps<"label">) {
  return <label data-slot="field-label" {...props} />;
}

export function FieldError({ children, ...props }: ComponentProps<"div">) {
  if (!children) return null;
  return <div role="alert" data-slot="field-error" {...props}>{children}</div>;
}

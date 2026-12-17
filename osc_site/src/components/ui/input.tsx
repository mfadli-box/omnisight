import { useId, type ComponentProps } from "react";
import { Field, FieldError, FieldLabel } from "./field";

export function Input(props: ComponentProps<"input">) {
  return <input data-slot="input" {...props} />;
}

type TextFieldProps = ComponentProps<"input"> & { label: string; error?: string };

export function TextField({ label, error, id, "aria-describedby": describedBy, ...props }: TextFieldProps) {
  const generatedId = useId();
  const inputId = id ?? generatedId;
  const errorId = error ? `${inputId}-error` : undefined;
  const descriptionIds = [describedBy, errorId].filter(Boolean).join(" ");

  return <Field data-invalid={!!error}>
    <FieldLabel htmlFor={inputId}>{label}</FieldLabel>
    <Input {...props} id={inputId} aria-invalid={!!error} aria-describedby={descriptionIds || undefined} />
    <FieldError id={errorId}>{error}</FieldError>
  </Field>;
}

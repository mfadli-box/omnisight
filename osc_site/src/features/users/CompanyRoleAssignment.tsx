"use client";

import { Controller, useFieldArray, useWatch, type Control, type UseFormSetValue } from "react-hook-form";
import { Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Field, FieldError } from "@/components/ui/field";
import { SearchableCombobox, type Option } from "@/components/ui/searchable-combobox";
import type { UserFormValues } from "@/features/users/schema";
import styles from "./users.module.css";

export type CompanyRoleOptions = Option & { roles: Option[] };

export function CompanyRoleAssignment({ control, setValue, companies, activeCompanyId, error }: {
  control: Control<UserFormValues>;
  setValue: UseFormSetValue<UserFormValues>;
  companies: CompanyRoleOptions[];
  activeCompanyId: string;
  error?: string;
}) {
  const { fields, append, remove } = useFieldArray({ control, name: "role_assignments" });
  const values = useWatch({ control, name: "role_assignments" }) ?? [];
  const available = companies.some((company) => company.roles.some((role) =>
    !values.some((item) => item.company_id === company.id && item.role_id === role.id),
  ));

  return <section className={styles.section} aria-label="Penugasan role">
    <div className={styles.sectionHeading}>
      <h3>Penugasan Role</h3>
      <Button variant="outline" disabled={fields.length >= 64 || !available}
        onClick={() => append({ company_id: activeCompanyId, role_id: "" })}>
        <Plus size={16} aria-hidden="true" /> Tambah Role
      </Button>
    </div>
    {fields.length === 0 && <p className={styles.muted}>Belum ada penugasan role.</p>}
    {fields.map((row, index) => {
      const current = values[index];
      const company = companies.find((item) => item.id === current?.company_id);
      const roleOptions = company?.roles.filter((role) => role.id === current?.role_id ||
        !values.some((entry, other) => other !== index && entry.company_id === current?.company_id && entry.role_id === role.id)) ?? [];
      return <div key={row.id} className={styles.assignment}>
        <Controller control={control} name={`role_assignments.${index}.company_id`} render={({ field, fieldState }) => {
          const errorId = fieldState.error ? `${field.name}-error` : undefined;
          return <Field data-invalid={fieldState.invalid}>
            <SearchableCombobox options={companies} value={field.value} label={`Perusahaan Akses ${index + 1}`}
              triggerRef={field.ref} errorId={errorId} onChange={(id) => {
                field.onChange(id);
                setValue(`role_assignments.${index}.role_id`, "", { shouldDirty: true });
              }} />
            <FieldError id={errorId}>{fieldState.error?.message}</FieldError>
          </Field>;
        }} />
        <Controller control={control} name={`role_assignments.${index}.role_id`} render={({ field, fieldState }) => {
          const errorId = fieldState.error ? `${field.name}-error` : undefined;
          return <Field data-invalid={fieldState.invalid}>
            <SearchableCombobox key={current?.company_id} options={roleOptions} value={field.value}
              label={`Role ${index + 1}`} triggerRef={field.ref} errorId={errorId} onChange={field.onChange} />
            <FieldError id={errorId}>{fieldState.error?.message}</FieldError>
          </Field>;
        }} />
        <Button variant="outline" size="icon" aria-label={`Hapus Penugasan ${index + 1}`} onClick={() => remove(index)}>
          <Trash2 size={17} aria-hidden="true" />
        </Button>
      </div>;
    })}
    <FieldError>{error}</FieldError>
  </section>;
}

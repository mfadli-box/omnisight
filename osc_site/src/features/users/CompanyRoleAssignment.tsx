"use client";

import { Controller, useFieldArray, useWatch, type Control, type UseFormSetValue } from "react-hook-form";
import { Plus, Trash2 } from "lucide-react";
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
      <h3>Penugasan role</h3>
      <button type="button" className={styles.secondary} disabled={fields.length >= 64 || !available}
        onClick={() => append({ company_id: activeCompanyId, role_id: "" })}>
        <Plus size={16} aria-hidden="true" /> Tambah role
      </button>
    </div>
    {fields.length === 0 && <p className={styles.muted}>Belum ada penugasan role.</p>}
    {fields.map((row, index) => {
      const current = values[index];
      const company = companies.find((item) => item.id === current?.company_id);
      const roleOptions = company?.roles.filter((role) => role.id === current?.role_id ||
        !values.some((entry, other) => other !== index && entry.company_id === current?.company_id && entry.role_id === role.id)) ?? [];
      return <div key={row.id} className={styles.assignment}>
        <Controller control={control} name={`role_assignments.${index}.company_id`} render={({ field, fieldState }) =>
          <div><SearchableCombobox options={companies} value={field.value} label={`Perusahaan akses ${index + 1}`}
            onChange={(id) => {
              field.onChange(id);
              setValue(`role_assignments.${index}.role_id`, "", { shouldDirty: true });
            }} />
            {fieldState.error && <p className={styles.fieldError}>{fieldState.error.message}</p>}
          </div>} />
        <Controller control={control} name={`role_assignments.${index}.role_id`} render={({ field, fieldState }) =>
          <div><SearchableCombobox key={current?.company_id} options={roleOptions} value={field.value}
            label={`Role ${index + 1}`} onChange={field.onChange} />
            {fieldState.error && <p className={styles.fieldError}>{fieldState.error.message}</p>}
          </div>} />
        <button type="button" className={styles.icon} aria-label={`Hapus penugasan ${index + 1}`} onClick={() => remove(index)}>
          <Trash2 size={17} aria-hidden="true" />
        </button>
      </div>;
    })}
    {error && <p className={styles.fieldError} role="alert">{error}</p>}
  </section>;
}

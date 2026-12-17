"use client";

import { useState } from "react";
import { Controller, useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import type { Company } from "@/types/company";
import { areaFormSchema, areaSchema, settingsError, type AreaRecord } from "@/features/settings/schema";
import { ActiveField, FormActions, saveSetting, SettingsDialog, TextField } from "./SettingsUi";
import styles from "./settings.module.css";

type Props = {
  company: Company;
  record: AreaRecord | null;
  close: () => void;
  saved: (record: AreaRecord) => void;
  notifyError: (message: string) => void;
};

export function AreaFormDialog({ company, record, close, saved, notifyError }: Props) {
  const [error, setError] = useState("");
  const { register, handleSubmit, control, formState: { errors, isDirty, isSubmitting } } = useForm({
    resolver: zodResolver(areaFormSchema),
    defaultValues: {
      area_code: record?.area_code ?? "",
      area_name: record?.area_name ?? "",
      is_active: record?.is_active ?? true,
    },
  });

  const submit = handleSubmit(async (values) => {
    setError("");
    const normalized = { ...values, area_code: values.area_code.toUpperCase() };
    const body = record ? {
      area_code: normalized.area_code === record.area_code ? undefined : normalized.area_code,
      area_name: normalized.area_name === record.area_name ? undefined : normalized.area_name,
      is_active: normalized.is_active === record.is_active ? undefined : normalized.is_active,
    } : normalized;
    if (Object.values(body).every((value) => value === undefined)) { close(); return; }
    try {
      const path = record ? `areas/${record.area_id}` : "areas";
      const result = areaSchema.parse(await saveSetting(company.id, path, !!record, body));
      if (result.company_id !== company.id) throw new Error("unexpected company");
      saved(result);
    } catch (failure) {
      const message = settingsError(failure, "area", true);
      setError(message);
      notifyError(message);
    }
  });

  return <SettingsDialog title={record ? "Edit Area" : "Tambah Area"} description={company.name} busy={isSubmitting} close={close}>
    <form className={styles.form} noValidate onSubmit={submit} aria-busy={isSubmitting}>
      <fieldset disabled={isSubmitting}>
        <TextField id="area-code" label="Kode Area" placeholder="XXX" maxLength={32} required autoComplete="off"
          error={errors.area_code?.message} {...register("area_code")} />
        <TextField id="area-name" label="Nama Area" placeholder="Nama Area" maxLength={160} required
          error={errors.area_name?.message} {...register("area_name")} />
        <Controller name="is_active" control={control} render={({ field }) =>
          <ActiveField ref={field.ref} checked={field.value} onCheckedChange={field.onChange} onBlur={field.onBlur} />} />
      </fieldset>
      {error && <p className={styles.fieldError} role="alert">{error}</p>}
      <FormActions busy={isSubmitting} disabled={!!record && !isDirty} />
    </form>
  </SettingsDialog>;
}

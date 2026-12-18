"use client";

import { hrisHint } from "@/lib/hris-url";

import { useState } from "react";
import { Controller, useForm, useWatch } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import type { z } from "zod";
import type { Company } from "@/types/company";
import { companyFormSchema, companySchema, settingsError, type CompanyRecord } from "@/features/settings/schema";
import { ActiveField, FormActions, saveSetting, SettingsDialog, TextField } from "./SettingsUi";
import styles from "./settings.module.css";

type Props = {
  company: Company;
  record: CompanyRecord | null;
  close: () => void;
  saved: (record: CompanyRecord) => void;
  notifyError: (message: string) => void;
};

export function CompanyFormDialog({ company, record, close, saved, notifyError }: Props) {
  const [error, setError] = useState("");
  const schema = companyFormSchema(record?.hris_link ?? "");
  const { register, handleSubmit, control, formState: { errors, isDirty, isSubmitting } } = useForm({
    resolver: zodResolver(schema),
    defaultValues: {
      company_code: record?.company_code ?? "",
      company_name: record?.company_name ?? "",
      hris_link: record?.hris_link ?? "",
      is_active: record?.is_active ?? true,
    },
  });
  const isActive = useWatch({ control, name: "is_active" });
  const endsSession = record?.company_id === company.id && record.is_active && !isActive;

  const submit = handleSubmit(async (values: z.infer<typeof schema>) => {
    setError("");
    const normalized = {
      ...values,
      company_code: values.company_code.toUpperCase(),
      hris_link: values.hris_link || null,
    };
    const body = record ? {
      company_code: normalized.company_code === record.company_code ? undefined : normalized.company_code,
      company_name: normalized.company_name === record.company_name ? undefined : normalized.company_name,
      hris_link: normalized.hris_link === record.hris_link ? undefined : normalized.hris_link,
      is_active: normalized.is_active === record.is_active ? undefined : normalized.is_active,
    } : normalized;
    if (Object.values(body).every((value) => value === undefined)) { close(); return; }
    try {
      const path = record ? `companies/${record.company_id}` : "companies";
      saved(companySchema.parse(await saveSetting(company.id, path, !!record, body)));
    } catch (failure) {
      const message = settingsError(failure, "company", true);
      setError(message);
      notifyError(message);
    }
  });

  return <SettingsDialog title={record ? "Edit perusahaan" : "Tambah perusahaan"}
    description={record ? record.company_name : "Isi identitas tenant dan tautan HRIS jika tersedia."} busy={isSubmitting} close={close}>
    <form className={styles.form} noValidate onSubmit={submit} aria-busy={isSubmitting}>
      <fieldset disabled={isSubmitting}>
        <TextField id="company-code" label="Kode perusahaan" placeholder="CKU" maxLength={32} required autoComplete="off"
          error={errors.company_code?.message} {...register("company_code")} />
        <TextField id="company-name" label="Nama perusahaan" placeholder="PT Circleka Indonesia Utama" maxLength={160} required
          error={errors.company_name?.message} {...register("company_name")} />
        <TextField id="company-hris" label="URL HRIS (opsional)" type="url" placeholder="https://hris.example.com/auth"
          hint={hrisHint}
          maxLength={2048} error={errors.hris_link?.message} {...register("hris_link")} />
        <Controller name="is_active" control={control} render={({ field }) =>
          <ActiveField ref={field.ref} checked={field.value} onCheckedChange={field.onChange} onBlur={field.onBlur} />} />
      </fieldset>
      {endsSession && <p className={styles.warning}>Menonaktifkan perusahaan ini akan mengakhiri sesi yang sedang digunakan.</p>}
      {error && <p className={styles.fieldError} role="alert">{error}</p>}
      <FormActions busy={isSubmitting} disabled={!!record && !isDirty} />
    </form>
  </SettingsDialog>;
}

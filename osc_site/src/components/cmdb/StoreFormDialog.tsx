"use client";

import { useState } from "react";
import { Controller, useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import * as Dialog from "@radix-ui/react-dialog";
import { LoaderCircle, X } from "lucide-react";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { apiClient } from "@/lib/api-client";
import { cmdbError, storeFormSchema, storeStatus, type Store, type StoreArea, type StoreFormValues } from "@/lib/validations/cmdb";
import type { Company } from "@/types/company";
import styles from "./stores.module.css";

type Props = {
  company: Company;
  areas: StoreArea[];
  store?: Store;
  initialArea?: string;
  onClose: () => void;
  onSaved: (message: string) => void;
};

export function StoreFormDialog({ company, areas, store, initialArea, onClose, onSaved }: Props) {
  const [error, setError] = useState("");
  const form = useForm<StoreFormValues>({
    resolver: zodResolver(storeFormSchema),
    defaultValues: {
      store_code: store?.store_code ?? "", store_name: store?.store_name ?? "",
      area_id: store?.area_id ?? initialArea ?? "", status: store?.status ?? "OFFLINE",
      ip_address: store?.ip_address ?? "", phone_type: store?.phone_type ?? "",
      phone_number: store?.phone_number ?? "", phone_imei: store?.phone_imei ?? "",
    },
  });
  const { errors, dirtyFields, isDirty, isSubmitting } = form.formState;

  const submit = form.handleSubmit(async (values) => {
    if (!areas.some(({ id }) => id === values.area_id)) {
      form.setError("area_id", { message: "Pilih area yang dapat Anda akses." });
      return;
    }
    setError("");
    const fields = {
      ...values, ip_address: values.ip_address || null, phone_type: values.phone_type || null,
      phone_number: values.phone_number || null, phone_imei: values.phone_imei || null,
    };
    const body = store ? Object.fromEntries(Object.entries(fields).filter(([field]) =>
      field !== "store_code" && dirtyFields[field as keyof StoreFormValues],
    )) : fields;
    try {
      await apiClient(store ? `cmdb/stores/${encodeURIComponent(store.store_code)}` : "cmdb/stores", {
        method: store ? "PUT" : "POST",
        headers: { "X-Company-ID": company.id, "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      onSaved(store ? "Perubahan toko tersimpan." : "Toko berhasil ditambahkan.");
    } catch (error) { setError(cmdbError(error)); }
  });

  function field(name: Exclude<keyof StoreFormValues, "area_id" | "status">, label: string, maxLength: number) {
    return <label className={styles.label}>{label}
      <input {...form.register(name)} maxLength={maxLength} readOnly={name === "store_code" && !!store}
        inputMode={name === "phone_imei" ? "numeric" : name === "phone_number" ? "tel" : undefined}
        autoComplete="off" aria-invalid={!!errors[name]} />
      {errors[name] && <span className={styles.fieldError} role="alert">{errors[name].message}</span>}
    </label>;
  }

  return <Dialog.Root open onOpenChange={(open) => { if (!open && !isSubmitting) onClose(); }}>
    <Dialog.Portal><Dialog.Overlay className={styles.overlay} />
      <Dialog.Content className={styles.dialog}>
        <header className={styles.heading}>
          <div><Dialog.Title>{store ? "Edit toko" : "Tambah toko"}</Dialog.Title><Dialog.Description>{company.name}</Dialog.Description></div>
          <Dialog.Close asChild><button type="button" disabled={isSubmitting} className={styles.iconButton} aria-label="Tutup dialog"><X size={20} /></button></Dialog.Close>
        </header>
        <form noValidate onSubmit={submit}>
          <fieldset className={styles.formGrid} disabled={isSubmitting}>
            {field("store_code", "Kode toko", 32)}
            {field("store_name", "Nama toko", 160)}
            <div><Controller control={form.control} name="area_id" render={({ field }) =>
              <SearchableCombobox label="Area toko" options={areas.map((area) => ({ id: area.id, name: `${area.code} · ${area.name}` }))}
                value={field.value} onChange={field.onChange} />
            } />{errors.area_id && <span role="alert" className={styles.fieldError}>{errors.area_id.message}</span>}</div>
            <div className={styles.formPair}>
              <label className={styles.label}>Status<select {...form.register("status")}>
                {storeStatus.options.map((status) => <option key={status} value={status}>{status}</option>)}
              </select></label>
              {field("ip_address", "Alamat IP", 45)}
            </div>
            <div className={styles.formPair}>
              {field("phone_type", "Model handphone", 128)}
              {field("phone_number", "Nomor telepon", 128)}
            </div>
            {field("phone_imei", "IMEI", 15)}
          </fieldset>
          {error && <p className={styles.formError} role="alert">{error}</p>}
          <footer className={styles.formActions}>
            <button type="button" className={styles.secondary} onClick={onClose} disabled={isSubmitting}>Batal</button>
            <button className={styles.primary} type="submit" disabled={isSubmitting || (!!store && !isDirty)}>
              {isSubmitting && <LoaderCircle size={16} className="spin" aria-hidden="true" />}
              {isSubmitting ? "Menyimpan…" : store ? "Simpan perubahan" : "Tambah toko"}
            </button>
          </footer>
        </form>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

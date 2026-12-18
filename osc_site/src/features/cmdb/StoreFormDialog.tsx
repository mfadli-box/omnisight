"use client";

import { Button } from "@/components/ui/button";
import { useState } from "react";
import { Controller, useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { Dialog, DialogContent, DialogTitle, DialogDescription, DialogClose } from "@/components/ui/dialog";
import { Field, FieldLabel, FieldError } from "@/components/ui/field";
import { TextField } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";
import { LoaderCircle, X } from "lucide-react";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { apiClient, ApiError } from "@/lib/api-client";
import { cmdbError, storeFormSchema, storeStatus, type Store, type StoreArea, type StoreFormValues } from "@/features/cmdb/schema";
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
    } catch (error) {
      if (!store && error instanceof ApiError && error.status === 409) {
        form.setError("store_code", { message: cmdbError(error) }, { shouldFocus: true });
      } else setError(cmdbError(error));
    }
  });

  function field(name: Exclude<keyof StoreFormValues, "area_id" | "status">, label: string, maxLength: number) {
    return <TextField label={label} {...form.register(name)} maxLength={maxLength}
      readOnly={name === "store_code" && !!store} error={errors[name]?.message}
      inputMode={name === "phone_imei" ? "numeric" : name === "phone_number" ? "tel" : undefined}
      autoComplete="off" />;
  }

  return <Dialog open onOpenChange={(open) => { if (!open && !isSubmitting) onClose(); }}>
    <DialogContent className={styles.dialog}>
        <header className={styles.heading}>
          <div><DialogTitle>{store ? "Edit toko" : "Tambah toko"}</DialogTitle><DialogDescription>{company.name}</DialogDescription></div>
          <DialogClose asChild><Button type="button" disabled={isSubmitting} variant="ghost" size="icon" aria-label="Tutup dialog"><X size={20} /></Button></DialogClose>
        </header>
        <form noValidate onSubmit={submit}>
          <fieldset className={styles.formGrid} disabled={isSubmitting}>
            {field("store_code", "Kode toko", 32)}
            {field("store_name", "Nama toko", 160)}
            <div><Controller control={form.control} name="area_id" render={({ field }) =>
              <SearchableCombobox label="Area toko" options={areas.map((area) => ({ id: area.id, name: `${area.code} · ${area.name}` }))}
                value={field.value} onChange={field.onChange} triggerRef={field.ref}
                errorId={errors.area_id ? "store-area-error" : undefined} />
            } /><FieldError id="store-area-error">{errors.area_id?.message}</FieldError></div>
            <div className={styles.formPair}>
              <Field data-invalid={!!errors.status}>
                <FieldLabel htmlFor="store-status">Status</FieldLabel>
                <NativeSelect id="store-status" {...form.register("status")} aria-invalid={!!errors.status}
                  aria-describedby={errors.status ? "store-status-error" : undefined}>
                  {storeStatus.options.map(status => <option key={status} value={status}>{status}</option>)}
                </NativeSelect>
                <FieldError id="store-status-error">{errors.status?.message}</FieldError>
              </Field>
              {field("ip_address", "Alamat IP", 45)}
            </div>
            <div className={styles.formPair}>
              {field("phone_type", "Model handphone", 128)}
              {field("phone_number", "Nomor telepon", 128)}
            </div>
            {field("phone_imei", "IMEI", 15)}
          </fieldset>
          <FieldError>{error}</FieldError>
          <footer className={styles.formActions}>
            <Button type="button" variant="outline" onClick={onClose} disabled={isSubmitting}>Batal</Button>
            <Button type="submit" disabled={isSubmitting || (!!store && !isDirty)}>
              {isSubmitting && <LoaderCircle size={16} className="spin" aria-hidden="true" />}
              {isSubmitting ? "Menyimpan…" : store ? "Simpan perubahan" : "Tambah toko"}
            </Button>
          </footer>
        </form>
    </DialogContent>
  </Dialog>;
}

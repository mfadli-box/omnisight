"use client";

import { useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { accountSchema, platforms, type Account } from "@/validations/hardware.schema";
import { registerAccount } from "@/services/hardware";
import type { Scope } from "@/validations/shell.schema";

export function AccountForm({ scope, store }: { scope: Scope; store: string }) {
  const { register, handleSubmit, reset, formState: { errors, isSubmitting } } = useForm<Account>({
    resolver: zodResolver(accountSchema), defaultValues: { account_type: "ShopeeFood", username: "", password: "" },
  });
  const [message, setMessage] = useState("");
  async function submit(account: Account) {
    setMessage("");
    try {
      await registerAccount(scope, store, account);
      reset();
      setMessage("Akun toko berhasil didaftarkan.");
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "Pendaftaran akun gagal.");
    }
  }
  return <section className="panel space-y-4">
    <h2 className="section-title">Daftarkan akun digital toko</h2>
    <form onSubmit={handleSubmit(submit)} onChange={() => setMessage("")}>
      <fieldset disabled={isSubmitting} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        <label className="label">Platform<select className="field mt-1" {...register("account_type")}>
          {platforms.map(name => <option key={name}>{name}</option>)}
        </select></label>
        <label className="label">Nama pengguna<input className="field mt-1" autoComplete="off" required
          maxLength={100} aria-invalid={!!errors.username} {...register("username")} />
          {errors.username && <span role="alert">Isi nama pengguna yang valid.</span>}</label>
        <label className="label">Kata sandi<input className="field mt-1" type="password" autoComplete="new-password"
          required aria-invalid={!!errors.password} {...register("password")} />
          {errors.password && <span role="alert">{errors.password.message}</span>}</label>
        <button type="submit" className="primary sm:w-fit">{isSubmitting ? "Mendaftarkan…" : "Daftarkan akun"}</button>
      </fieldset>
    </form>
    <p role="status">{message}</p>
  </section>;
}

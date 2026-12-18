"use client";

import { Button } from "@/components/ui/button";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import type { Company } from "@/types/company";
import Link from "next/link";
import { useState } from "react";
import * as Tabs from "@radix-ui/react-tabs";
import { ArrowLeft, CreditCard, EthernetPort, LayoutGrid, MapPin, Monitor, Smartphone, Store, TvMinimal, WalletCards } from "lucide-react";
import { Card } from "@/components/ui/card";
import { storeDetailSchema, storeOptionsSchema } from "@/features/cmdb/schema";
import { useCompanyStore } from "@/store/useCompanyStore";
import { StatusBadge, StoreFacts, StoreSkeleton, StoreToast } from "./StoreUI";
import { useCmdbResource } from "./useCmdbResource";
import { AccountTab } from "./tabs/AccountTab";
import { DigisignTab } from "./tabs/DigisignTab";
import { EdcTab } from "./tabs/EdcTab";
import { PosTab } from "./tabs/PosTab";
import styles from "./stores.module.css";

const tabs = [
  { value: "overview", label: "Overview", icon: LayoutGrid },
  { value: "pos", label: "POS Kasir", icon: Monitor },
  { value: "accounts", label: "Akun & Merchant", icon: WalletCards },
  { value: "edc", label: "EDC Bank", icon: CreditCard },
  { value: "digisign", label: "Digisign", icon: TvMinimal },
];

function StoreDetail({ company, code }: { company: Company; code: string }) {
  const [revision, setRevision] = useState(0);
  const response = useCmdbResource(company.id, `cmdb/stores/${encodeURIComponent(code)}`, storeDetailSchema, revision);
  const options = useCmdbResource(company.id, "cmdb/stores/options", storeOptionsSchema, revision)?.data;
  const detail = response?.data;
  const canExport = options?.can_export === true;

  return <section className={styles.workspace} aria-label={`Detail toko ${code}`}>
    <Link className={styles.back} href="/cmdb/stores"><ArrowLeft size={17} aria-hidden="true" /> Kembali ke aset toko</Link>
    {!response && <StoreSkeleton message="Memuat detail toko" />}
    {response?.error && <>
      <Card className={styles.emptyCard}><h1>{code}</h1><p>Detail toko tidak tersedia.</p></Card>
      <StoreToast message={response.error} error><Button variant="outline" onClick={() => setRevision((value) => value + 1)}>Coba lagi</Button></StoreToast>
    </>}
    {detail && <>
      <Card className={styles.detailHeader}>
        <div className={styles.pageTitle}><span className={styles.featureIcon}><Store size={25} aria-hidden="true" /></span>
          <div><code>{detail.store_code}</code><h1>{detail.store_name}</h1><p>{company.name}</p></div></div>
        <div className={styles.headerFacts}>
          <span><MapPin size={16} aria-hidden="true" /> {detail.area_code} · {detail.area_name}</span>
          <span><EthernetPort size={16} aria-hidden="true" /> <code>{detail.ip_address ?? "—"}</code></span>
          <StatusBadge status={detail.status} />
        </div>
      </Card>
      <Tabs.Root defaultValue="overview" className={styles.workspace}>
        <Tabs.List className={styles.tabs} aria-label="Detail aset toko">
          {tabs.map(({ value, label, icon: Icon }) => <Tabs.Trigger key={value} value={value} className={styles.tab}>
            <Icon size={17} aria-hidden="true" /> {label}
          </Tabs.Trigger>)}
        </Tabs.List>
        <Tabs.Content value="overview" className={styles.panel}>
          <div className={styles.overview}>
            <Card className={styles.factsCard}><h2><MapPin size={18} aria-hidden="true" /> Lokasi & jaringan</h2>
              <StoreFacts entries={[["Area / Regional", `${detail.area_code} · ${detail.area_name}`], ["Alamat IP", detail.ip_address]]} />
            </Card>
            <Card className={styles.factsCard}><h2><Smartphone size={18} aria-hidden="true" /> Handphone toko</h2>
              <StoreFacts entries={[["Model", detail.phone_type], ["Nomor telepon", detail.phone_number], ["IMEI", detail.phone_imei]]} />
            </Card>
          </div>
        </Tabs.Content>
        <Tabs.Content value="pos" className={styles.panel}><PosTab rows={detail.pos} code={code} canExport={canExport} /></Tabs.Content>
        <Tabs.Content value="accounts" className={styles.panel}><AccountTab rows={detail.accounts} code={code} canExport={canExport} /></Tabs.Content>
        <Tabs.Content value="edc" className={styles.panel}><EdcTab rows={detail.edc} code={code} canExport={canExport} /></Tabs.Content>
        <Tabs.Content value="digisign" className={styles.panel}><DigisignTab data={detail.digisign} code={code} canExport={options?.can_export_digisign === true} /></Tabs.Content>
      </Tabs.Root>
    </>}
  </section>;
}

export function StoreDetailView({ code }: { code: string }) {
  const company = useWorkspaceCompany();
  const activeCompany = useCompanyStore((state) => state.currentCompanyId);
  return activeCompany === company.id ? <StoreDetail key={`${company.id}:${code}`} company={company} code={code} />
    : <StoreSkeleton message="Menyiapkan sesi perusahaan" />;
}

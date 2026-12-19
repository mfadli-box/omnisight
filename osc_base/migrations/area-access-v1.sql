-- Jalankan dalam satu transaksi. Penempatan profil tidak memberikan hak akses.
INSERT INTO public.dat_sub_module(module_id, sub_code, sub_name)
SELECT id, 'SM04', 'Akses Area Pengguna' FROM public.dat_module WHERE code = 'SM'
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.trx_role_permission(role_id, sub_module_id, can_view, can_update)
SELECT r.id, s.sub_module_id, true, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE r.company_id IS NULL AND r.code = 'SA' AND s.sub_code = 'SM04'
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

-- Satu cakupan untuk pemilih dan mutasi. Area nonaktif hanya boleh dicabut.
CREATE OR REPLACE FUNCTION public.delegable_areas(actor uuid, target uuid)
RETURNS TABLE(id uuid, code text, name text, active boolean, assigned boolean)
LANGUAGE sql STABLE SET search_path = pg_catalog AS $$
    SELECT a.id, a.area_code::text, a.name, a.is_active, t.area_id IS NOT NULL
    FROM public.dat_area a
    LEFT JOIN public.trx_user_area_access t
      ON (t.company_id,t.area_id,t.user_id) = (a.company_id,a.id,target)
    WHERE a.company_id = nullif(current_setting('omnisight.company_id',true),'')::uuid
      AND actor <> target AND (a.is_active OR t.area_id IS NOT NULL)
      AND (EXISTS (
          SELECT FROM public.trx_user_company_role x JOIN public.dat_role r ON r.id = x.role_id
          WHERE x.user_id = actor AND x.company_id = a.company_id AND x.is_active
            AND x.platform_scope AND r.company_id IS NULL AND r.code = 'SA'
      ) OR EXISTS (
          SELECT FROM public.trx_user_area_access x
          WHERE (x.user_id,x.company_id,x.area_id) = (actor,a.company_id,a.id)
      ))
$$;

CREATE OR REPLACE FUNCTION public.change_area_access(
    actor uuid, session_id uuid, target uuid, additions uuid[], removals uuid[]
) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    tenant uuid := nullif(current_setting('omnisight.company_id',true),'')::uuid;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended('omnisight.rbac:' || tenant::text, 0));
    IF actor IS NOT DISTINCT FROM target OR NOT EXISTS (
        SELECT FROM public.trx_auth_session s
        JOIN public.dat_user u ON u.id = s.user_id AND u.status = 'ACTIVE'
        JOIN public.dat_company c ON c.id = s.company_id AND c.is_active
        JOIN public.trx_user_company_role a ON a.company_id = s.company_id AND a.user_id = s.user_id AND a.is_active
        JOIN public.trx_role_permission p ON p.role_id = a.role_id
        JOIN public.dat_sub_module m ON m.sub_module_id = p.sub_module_id
        WHERE s.id = session_id AND s.user_id = actor AND s.company_id = tenant
          AND s.refresh_id IS NOT NULL AND s.expires_at > now()
        HAVING bool_or(m.sub_code = 'SM01' AND p.can_view)
           AND bool_or(m.sub_code = 'SM04' AND p.can_view)
           AND bool_or(m.sub_code = 'SM04' AND p.can_update)
    ) OR NOT EXISTS (
        SELECT FROM public.trx_user_company_access WHERE user_id = target AND company_id = tenant
    ) THEN
        RAISE EXCEPTION 'Akses area ditolak' USING ERRCODE = '42501';
    END IF;

    IF additions IS NULL OR removals IS NULL OR cardinality(additions || removals) NOT BETWEEN 1 AND 256
       OR cardinality(additions || removals) <> (
          SELECT count(*) FROM public.delegable_areas(actor,target) a
          WHERE (a.id = ANY(additions) AND a.active) OR a.id = ANY(removals)
       ) THEN
        RAISE EXCEPTION 'Pilihan area di luar cakupan' USING ERRCODE = '42501';
    END IF;
    IF EXISTS (SELECT FROM public.delegable_areas(actor,target) a
               WHERE (a.assigned AND a.id = ANY(additions)) OR (NOT a.assigned AND a.id = ANY(removals))) THEN
        RAISE EXCEPTION 'Penugasan telah berubah' USING ERRCODE = '40001';
    END IF;
    DELETE FROM public.trx_user_area_access
      WHERE user_id = target AND company_id = tenant AND area_id = ANY(removals);
    INSERT INTO public.trx_user_area_access(user_id,company_id,area_id)
      SELECT target,tenant,unnest(additions);
    INSERT INTO public.log_audit_trail(company_id,user_id,module_code,action_type,resource_id,old_state,new_state,http_status)
      VALUES (tenant,actor,'SM04','UPDATE',target::text,
              jsonb_build_object('area_ids',removals),jsonb_build_object('area_ids',additions),204);
END
$$;
REVOKE ALL ON FUNCTION public.delegable_areas(uuid,uuid),
    public.change_area_access(uuid,uuid,uuid,uuid[],uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.delegable_areas(uuid,uuid),
    public.change_area_access(uuid,uuid,uuid,uuid[],uuid[]) TO omnisight_user;

-- Hanya AM05 yang dapat memperluas cakupan. Modul lain tetap memakai akses area eksplisit.
CREATE OR REPLACE FUNCTION public.store_ho(tenant uuid, area_code text)
RETURNS boolean LANGUAGE sql STABLE SET search_path = pg_catalog AS $$
    SELECT EXISTS (SELECT FROM public.dat_company c WHERE c.id = tenant
        AND area_code IN ('HO', c.company_code || '-HO'))
$$;

CREATE OR REPLACE FUNCTION public.store_area_allowed(tenant uuid, area uuid)
RETURNS boolean LANGUAGE sql STABLE SET search_path = pg_catalog AS $$
    SELECT public.cmdb_area_allowed(tenant, area) OR (
        current_setting('omnisight.section', true) = 'AM05'
        AND tenant = nullif(current_setting('omnisight.company_id',true),'')::uuid
        AND EXISTS (SELECT FROM public.dat_area a WHERE a.company_id = tenant AND a.id = area)
        AND (EXISTS (
            SELECT FROM public.trx_user_company_role x JOIN public.dat_role r ON r.id = x.role_id
            WHERE x.company_id = tenant AND x.user_id = nullif(current_setting('omnisight.user_id',true),'')::uuid
              AND x.is_active AND r.company_id IS NULL AND r.code IN ('SA','CA')
        ) OR EXISTS (
            SELECT FROM public.trx_user_area_access x
            JOIN public.dat_area a ON (a.company_id,a.id) = (x.company_id,x.area_id)
            WHERE x.company_id = tenant AND x.user_id = nullif(current_setting('omnisight.user_id',true),'')::uuid
              AND a.is_active AND public.store_ho(tenant,a.area_code)
        ))
    )
$$;
REVOKE ALL ON FUNCTION public.store_ho(uuid,text), public.store_area_allowed(uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.store_ho(uuid,text), public.store_area_allowed(uuid,uuid) TO omnisight_user;
ALTER POLICY tenant_scope ON public.dat_store USING (
    company_id = nullif(current_setting('omnisight.company_id',true),'')::uuid
    AND public.store_area_allowed(company_id,area_id)
);

-- Jangan promosikan penugasan lama menjadi HO lewat edit master.
CREATE OR REPLACE FUNCTION public.guard_store_ho_promotion()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    IF TG_TABLE_NAME = 'dat_area' THEN
        IF NEW.is_active AND public.store_ho(NEW.company_id, NEW.code)
           AND NOT (OLD.is_active AND public.store_ho(OLD.company_id, OLD.code))
           AND EXISTS (SELECT FROM public.trx_user_area_access x
                       WHERE x.company_id = OLD.company_id AND x.area_id = OLD.id) THEN
            RAISE EXCEPTION 'Tinjau dan cabut penugasan area sebelum menjadikannya HO' USING ERRCODE = '42501';
        END IF;
    ELSIF NEW.code IS DISTINCT FROM OLD.code AND EXISTS (
        SELECT FROM public.dat_area a JOIN public.trx_user_area_access x
          ON (x.company_id,x.area_id) = (a.company_id,a.id)
        WHERE a.company_id = OLD.id AND a.is_active AND a.code = NEW.code || '-HO'
    ) THEN
        RAISE EXCEPTION 'Kode perusahaan akan memperluas akses toko' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION public.guard_store_ho_promotion() FROM PUBLIC;
CREATE OR REPLACE TRIGGER guard_store_ho_area BEFORE UPDATE OF code,is_active ON public.dat_area
FOR EACH ROW EXECUTE FUNCTION public.guard_store_ho_promotion();
CREATE OR REPLACE TRIGGER guard_store_ho_company BEFORE UPDATE OF code ON public.dat_company
FOR EACH ROW EXECUTE FUNCTION public.guard_store_ho_promotion();

-- Pembacaan area oleh role API dibatasi ke grant pengguna atau penempatan Agent.
ALTER TABLE public.dat_area ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS dat_area_app_read ON public.dat_area;
CREATE POLICY dat_area_app_read ON public.dat_area
    FOR SELECT TO omnisight_app
    USING (
        (
            company_id::text = current_setting('omnisight.company_id', true)
            AND EXISTS (
                SELECT 1 FROM public.trx_user_area AS grant_area
                WHERE grant_area.company_id = dat_area.company_id
                  AND grant_area.area_id = dat_area.area_id
                  AND grant_area.user_id::text = current_setting('omnisight.user_id', true)
            )
        )
        OR EXISTS (
            SELECT 1 FROM public.dat_server AS server
            WHERE server.company_id = dat_area.company_id
              AND server.area_id = dat_area.area_id
              AND server.agent_node_id = nullif(current_setting('omnisight.agent_id', true), '')
              AND server.is_active
        )
    );

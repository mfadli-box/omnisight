FROM postgis/postgis:16-3.6-alpine AS schema
COPY migrations/*.sql /init/
RUN mv /init/001_create_cmdb_schema.sql /init/012_create_cmdb_schema.sql \
    && mv /init/003_create_settings_schema.sql /init/013_create_settings_schema.sql
COPY seeds/002_rbac_seed.sql /init/009_rbac_seed.sql
COPY seeds/005_settings_seed.sql /init/014_settings_seed.sql
COPY 900-runtime-role.sh /init/

FROM postgis/postgis:16-3.6-alpine
COPY --from=schema /init/ /docker-entrypoint-initdb.d/
USER postgres

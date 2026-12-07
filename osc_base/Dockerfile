FROM scratch AS schema
COPY migrations/*.sql /init/
COPY 900-runtime-role.sh /init/

FROM postgis/postgis:16-3.6-alpine
COPY --from=schema /init/ /docker-entrypoint-initdb.d/
USER postgres

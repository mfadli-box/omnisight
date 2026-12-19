FROM postgres:19.0-alpine@sha256:5ff02674c0b20dbb699e58729e56619dec69c9f3f691f303b629c0326f552c89
RUN apk add --no-cache --upgrade "krb5-libs=1.22.4-r0" "busybox=1.38.0-r13"

# Entrypoint sudah berjalan sebagai postgres dan tidak memerlukan pergantian UID.
RUN rm -f /usr/local/bin/gosu

COPY migrations/final-v1.sql /usr/local/share/omnisight/final-v1.sql
COPY migrations/platform-v1.sql /usr/local/share/omnisight/platform-v1.sql
COPY migrations/site-v1.sql /usr/local/share/omnisight/site-v1.sql
COPY migrations/role-sa-v1.sql /usr/local/share/omnisight/role-sa-v1.sql
COPY migrations/navigation-v1.sql /usr/local/share/omnisight/navigation-v1.sql
COPY migrations/agent-identity-v1.sql /usr/local/share/omnisight/agent-identity-v1.sql
COPY migrations/status-page-v1.sql /usr/local/share/omnisight/status-page-v1.sql
COPY migrations/alert-management-v1.sql /usr/local/share/omnisight/alert-management-v1.sql
COPY migrations/blacklist-archive-v1.sql /usr/local/share/omnisight/blacklist-archive-v1.sql
COPY migrations/area-access-v1.sql /usr/local/share/omnisight/area-access-v1.sql
COPY pg_hba.conf /etc/omnisight/pg_hba.conf
COPY --chmod=755 900-bootstrap.sh /docker-entrypoint-initdb.d/900-bootstrap.sh

USER postgres
CMD ["postgres", "-c", "hba_file=/etc/omnisight/pg_hba.conf"]

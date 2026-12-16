FROM postgres:19.0-alpine@sha256:5ff02674c0b20dbb699e58729e56619dec69c9f3f691f303b629c0326f552c89

COPY migrations/final-v1.sql /usr/local/share/omnisight/final-v1.sql
COPY pg_hba.conf /etc/omnisight/pg_hba.conf
COPY --chmod=755 900-bootstrap.sh /docker-entrypoint-initdb.d/900-bootstrap.sh

USER postgres
CMD ["postgres", "-c", "hba_file=/etc/omnisight/pg_hba.conf"]

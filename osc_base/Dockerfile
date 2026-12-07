FROM postgres:16-alpine
# The entrypoint runs as postgres, so it never needs the root helper.
RUN apk upgrade --no-cache && rm /usr/local/bin/gosu
COPY migrations/*.sql /docker-entrypoint-initdb.d/
COPY 900-runtime-role.sh /docker-entrypoint-initdb.d/
USER postgres

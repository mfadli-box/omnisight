FROM rust:1.99-alpine AS build
RUN apk add --no-cache build-base
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked && strip -o /osc_rest target/release/osc_rest

FROM alpine:3.24 AS certificates
RUN apk add --no-cache ca-certificates

FROM scratch
COPY --from=certificates /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /osc_rest /bin/osc_rest
USER 10001:10001
ENTRYPOINT ["/bin/osc_rest"]

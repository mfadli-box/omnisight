FROM rust:1.100.1-alpine@sha256:c6960dd750ad4a06efd73e75447531ad775fd0c29922c20760af6cb3828b8012 AS build
RUN apk add --no-cache build-base
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo clean --release -p osc_rest \
    && cargo build --release --locked -j 3 \
    && strip -o /osc_rest target/release/osc_rest

FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e AS runtime
RUN apk upgrade --no-cache && apk add --no-cache ca-certificates "busybox=1.38.0-r13"
COPY --from=build /osc_rest /bin/osc_rest
USER 10001:10001
ENTRYPOINT ["/bin/osc_rest"]

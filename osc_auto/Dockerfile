FROM golang:1.27.5-alpine@sha256:cf40e1b34de12ac6ed54971f02603801f1ae6071e4cf469d34af8b5f7ac5be3b AS build
WORKDIR /app
COPY go.mod go.sum ./
RUN go mod download
COPY cmd ./cmd
COPY internal ./internal
COPY packaging ./packaging
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /omnisight-agent ./cmd/omnisight-agent

FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e AS certificates
RUN apk add --no-cache ca-certificates

RUN mkdir -p /var/lib/osc-agent && chmod 0700 /var/lib/osc-agent

FROM scratch
COPY --from=certificates --chown=10001:10001 /var/lib/osc-agent /var/lib/osc-agent
COPY --from=certificates /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /omnisight-agent /bin/omnisight-agent
USER 10001:10001
ENTRYPOINT ["/bin/omnisight-agent"]

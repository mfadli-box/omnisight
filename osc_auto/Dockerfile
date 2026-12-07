FROM golang:1.26-alpine AS build
WORKDIR /app
COPY go.mod go.sum ./
RUN go mod download
COPY cmd ./cmd
COPY internal ./internal
COPY packaging ./packaging
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /omnisight-agent ./cmd/omnisight-agent

FROM alpine:3.23 AS certificates
RUN apk add --no-cache ca-certificates

FROM scratch
COPY --from=certificates /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /omnisight-agent /bin/omnisight-agent
USER 10001:10001
ENTRYPOINT ["/bin/omnisight-agent"]

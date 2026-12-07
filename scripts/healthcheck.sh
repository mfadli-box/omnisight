#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
services=(osc_base osc_rest osc_site osc_auto)
wait_seconds=0
if [[ $# -ne 0 ]]; then
    if [[ $# -ne 2 || $1 != --wait || ! $2 =~ ^[1-9][0-9]{0,5}$ ]]; then
        printf 'Penggunaan: %s [--wait DETIK]\n' "$0" >&2
        exit 2
    fi
    wait_seconds=$2
fi

deadline=$((SECONDS + wait_seconds))
while true; do
    summary=()
    ready=true
    for service in "${services[@]}"; do
        if ! ids=$(docker compose ps --all --quiet "$service"); then
            exit 1
        fi
        if [[ -z $ids ]]; then
            summary+=("$service missing")
            ready=false
            continue
        fi
        for id in $ids; do
            if ! state=$(docker inspect --format '{{.State.Status}}/{{if .State.Health}}{{.State.Health.Status}}{{else}}no-healthcheck{{end}}' "$id"); then
                state=unavailable
            fi
            summary+=("$service $state")
            if [[ $state != running/healthy ]]; then
                ready=false
            fi
        done
    done

    if [[ $ready == true ]]; then
        printf '%s\n' "${summary[@]}"
        exit 0
    fi
    if (( SECONDS >= deadline )); then
        printf '%s\n' "${summary[@]}" >&2
        docker compose ps --all >&2
        exit 1
    fi
    sleep 2
done

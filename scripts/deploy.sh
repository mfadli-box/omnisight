#!/usr/bin/env bash
set -euo pipefail
umask 077

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd -- "$root"
services=(osc_base osc_rest osc_site osc_auto)
wait_seconds=${OMNISIGHT_DEPLOY_TIMEOUT:-180}
if [[ ! $wait_seconds =~ ^[1-9][0-9]{0,5}$ ]]; then
    printf 'OMNISIGHT_DEPLOY_TIMEOUT harus berupa bilangan bulat positif.\n' >&2
    exit 2
fi

project=$(docker compose config --format json |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["name"])')
export COMPOSE_PROJECT_NAME="$project"
state_dir=${OMNISIGHT_DEPLOY_STATE_DIR:-${XDG_STATE_HOME:-$HOME/.local/state}/omnisight}/$project
mkdir -p -- "$state_dir"
exec 9>"$state_dir/deploy.lock"
if ! flock -n 9; then
    printf 'Deployment lain sedang berjalan untuk %s.\n' "$project" >&2
    exit 1
fi
known_good=$state_dir/healthy-compose-osc.json
working_config=$(mktemp "$state_dir/compose.XXXXXXXX")

compose_file() {
    docker compose --project-directory "$root" -f "$1" "${@:2}"
}

save_healthy_config() {
    local service container image tag
    local -a images=()
    docker compose config --format json > "$working_config" || return
    for service in "${services[@]}"; do
        container=$(docker compose ps --quiet "$service") || return
        [[ -n $container && $container != *$'\n'* ]] || return 1
        image=$(docker inspect --format '{{.Image}}' "$container") || return
        tag="omnisight-rollback/$project-$service:${image#sha256:}"
        docker image tag "$image" "$tag" || return
        images+=("$service=$tag")
    done
    python3 - "$working_config" "${images[@]}" <<'PY' || return
import json
import sys
from pathlib import Path

path = Path(sys.argv[1])
config = json.loads(path.read_text())
for entry in sys.argv[2:]:
    service, image = entry.split("=", 1)
    config["services"][service].pop("build", None)
    config["services"][service].update(image=image, pull_policy="never")
path.write_text(json.dumps(config))
PY
    # Salinan staging dan manifest berada di filesystem yang sama.
    mv -f -- "$working_config" "$known_good" || return
    working_config=$(mktemp "$state_dir/compose.XXXXXXXX")
}

rollback_pending=false
finish() {
    local result=$?
    trap - EXIT
    rm -f -- "$working_config"
    if [[ $result -ne 0 && $rollback_pending == true ]]; then
        if [[ -s $known_good ]]; then
            printf 'Memulihkan deployment terakhir yang sehat.\n' >&2
            if compose_file "$known_good" up -d --no-build --wait --wait-timeout "$wait_seconds" &&
                COMPOSE_FILE="$known_good" "$root/scripts/healthcheck.sh" --wait "$wait_seconds"; then
                printf 'Rollback selesai. Keempat layanan sehat.\n' >&2
            else
                printf 'Rollback gagal mencapai status sehat.\n' >&2
            fi
        else
            printf 'Belum ada deployment sehat. Menghentikan layanan kandidat.\n' >&2
            docker compose stop --timeout 5 "${services[@]}" || true
        fi
    fi
    exit "$result"
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

rollback_pending=true
# Selaraskan image kontainer dengan hasil build sebelum menyimpan acuan rollback.
docker compose up -d --build --force-recreate --wait --wait-timeout "$wait_seconds"
"$root/scripts/healthcheck.sh" --wait "$wait_seconds"
save_healthy_config
rollback_pending=false
printf 'Deployment %s sehat.\n' "$project"

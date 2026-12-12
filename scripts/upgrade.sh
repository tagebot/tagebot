#!/usr/bin/env bash
set -Eeuo pipefail

# Run from the deployment directory; Compose resolves .env and relative volumes
# there. TAGEBOT_IMAGE may be supplied by .env or as an argument. Legacy
# TELEOPS_* variables are still accepted for existing deployments.
ROOT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT_DIR"
compose=(docker compose --project-directory "$ROOT_DIR" -f "$ROOT_DIR/docker-compose.image.yml")
compose_override=${TAGEBOT_COMPOSE_OVERRIDE:-${TELEOPS_COMPOSE_OVERRIDE:-}}
if [[ -n $compose_override ]]; then
  [[ -f $compose_override ]] || { echo 'Compose override does not exist' >&2; exit 1; }
  compose+=(-f "$compose_override")
elif [[ -f docker-compose.override.yml ]]; then
  compose+=(-f "$ROOT_DIR/docker-compose.override.yml")
fi

mode=upgrade
if [[ ${1:-} == rollback ]]; then
  [[ ${2:-} == --schema-compatible && $# -eq 2 ]] || { echo 'Usage: upgrade.sh rollback --schema-compatible (after verifying database schema compatibility)' >&2; exit 2; }
  mode=rollback
elif (( $# > 1 )); then
  echo 'Usage: upgrade.sh [IMAGE] | rollback --schema-compatible' >&2; exit 2
elif (( $# == 1 )); then
  export TAGEBOT_IMAGE=$1
fi

command -v docker >/dev/null
command -v python3 >/dev/null
lock="$ROOT_DIR/.teleops-upgrade.lock"
if ! mkdir "$lock" 2>/dev/null; then
  echo 'Another upgrade is running, or the upgrade lock needs inspection' >&2; exit 1
fi
trap 'rmdir -- "$lock" 2>/dev/null || true' EXIT
previous="$ROOT_DIR/.teleops-previous-image"
if [[ $mode == rollback ]]; then
  [[ -r $previous ]] || { echo 'No previous image was recorded' >&2; exit 1; }
  IFS= read -r TAGEBOT_IMAGE < "$previous"
  [[ $TAGEBOT_IMAGE =~ ^sha256:[0-9a-f]{64}$ ]] || { echo 'Invalid previous image record' >&2; exit 1; }
  export TAGEBOT_IMAGE
  docker image inspect "$TAGEBOT_IMAGE" >/dev/null || { echo 'Previous image is unavailable locally' >&2; exit 1; }
fi

"${compose[@]}" config --quiet
container=$("${compose[@]}" ps --all -q teleops)
if [[ $(printf '%s\n' "$container" | sed '/^$/d' | wc -l) -gt 1 ]]; then
  echo 'Multiple application containers found; stop and investigate' >&2; exit 1
fi
old_image=
if [[ -n $container ]]; then
  old_image=$(docker inspect --format '{{.Image}}' "$container")
  [[ $old_image =~ ^sha256:[0-9a-f]{64}$ ]] || { echo 'Could not identify existing image' >&2; exit 1; }
  # Capture Compose JSON and Docker inspect privately; never print secrets.
  python3 - "$container" "${compose[@]}" <<'PY'
import json, subprocess, sys
container, compose = sys.argv[1], sys.argv[2:]
old = json.loads(subprocess.run(['docker','inspect',container], check=True, capture_output=True, text=True).stdout)[0]
new = json.loads(subprocess.run(compose+['config','--format','json'], check=True, capture_output=True, text=True).stdout)
oldenv = dict(x.split('=',1) for x in old['Config']['Env'] if '=' in x)
newenv = new['services']['teleops']['environment']
for key in ('APP_SECRET','DATABASE_URL'):
    if not oldenv.get(key) or oldenv.get(key) != newenv.get(key):
        sys.exit(key + ' differs from the existing container; resolve configuration before upgrading')
PY
  python3 "$ROOT_DIR/scripts/upgrade_database.py" preflight "$container" "$ROOT_DIR/backups"
fi

if [[ $mode == upgrade ]]; then
  "${compose[@]}" pull teleops
fi
if [[ -n $container ]]; then
  was_running=$(docker inspect --format '{{.State.Running}}' "$container")
  "${compose[@]}" stop teleops
  if ! python3 "$ROOT_DIR/scripts/upgrade_database.py" backup "$container" "$ROOT_DIR/backups"; then
    echo 'Backup failed; the new image was not started.' >&2
    if [[ $was_running == true ]]; then "${compose[@]}" start teleops || true; fi
    exit 1
  fi
  umask 077
  printf '%s\n' "$old_image" > "$previous.tmp"
  mv -f -- "$previous.tmp" "$previous"
fi

if ! "${compose[@]}" up -d --no-deps --no-build --pull never teleops; then
  echo 'Application failed to start. Database migrations may have run; inspect compatibility before any rollback.' >&2
  "${compose[@]}" stop teleops >/dev/null 2>&1 || true
  exit 1
fi
container=$("${compose[@]}" ps -q teleops)
for ((attempt=0; attempt<30; attempt++)); do
  state=$(docker inspect --format '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{else}}no-healthcheck{{end}}' "$container") || break
  if [[ $state == 'running healthy' ]]; then
    echo 'Application is healthy. The health endpoint is a liveness check; verify business readiness separately.'
    exit 0
  fi
  if [[ $state == *unhealthy* || $state == exited* || $state == dead* || $state == *no-healthcheck* ]]; then break; fi
  sleep 5
done
"${compose[@]}" stop teleops >/dev/null 2>&1 || true
echo 'Application did not become healthy and was stopped. Migrations may have run; inspect the backup and schema before rollback.' >&2
exit 1

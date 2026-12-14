#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$HOME/.bun/bin:$PATH"

if ! command -v kitty >/dev/null 2>&1; then
  echo "Error: kitty not found on PATH." >&2
  exit 1
fi

echo "Starting PostgreSQL..."
docker compose -f "$REPO_ROOT/compose.yaml" up -d db

echo "Waiting for PostgreSQL to accept connections..."
pg_ready=false
for _ in $(seq 1 30); do
  if docker compose -f "$REPO_ROOT/compose.yaml" exec -T db pg_isready -U payra -d payra >/dev/null 2>&1; then
    pg_ready=true
    break
  fi
  sleep 0.5
done
if [[ "$pg_ready" != true ]]; then
  echo "Error: PostgreSQL did not become ready in time." >&2
  exit 1
fi

if [[ -f "$REPO_ROOT/payra-media/.env" && -f "$REPO_ROOT/payra-media/garage.toml" ]]; then
  echo "Starting Garage media store..."
  docker compose -f "$REPO_ROOT/payra-media/compose.yaml" up -d garage
fi

USER_SHELL="${SHELL:-/bin/bash}"

if [[ -n "${KITTY_WINDOW_ID:-}" ]] && command -v kitten >/dev/null 2>&1 && kitten @ ls >/dev/null 2>&1; then
  echo "Opening 3 tabs in the current Kitty window..."
  kitten @ launch --type=tab --keep-focus --tab-title "payra-api" \
    --cwd "$REPO_ROOT/server" --env "PATH=$PATH" \
    "$USER_SHELL" -c "cargo run --bin payra; exec $USER_SHELL"
  kitten @ launch --type=tab --keep-focus --tab-title "sms-scheduler" \
    --cwd "$REPO_ROOT/server" --env "PATH=$PATH" \
    "$USER_SHELL" -c "cargo run --bin sms_scheduler; exec $USER_SHELL"
  kitten @ launch --type=tab --keep-focus --tab-title "payra-ui" \
    --cwd "$REPO_ROOT/ui" --env "PATH=$PATH" \
    "$USER_SHELL" -c "bun --bun run dev; exec $USER_SHELL"
  exit 0
fi

if [[ -n "${KITTY_WINDOW_ID:-}" ]]; then
  echo "Note: Kitty remote control is disabled, so opening a separate window instead."
  echo "To open tabs in this same window, add 'allow_remote_control yes' to ~/.config/kitty/kitty.conf and restart Kitty."
fi

echo "Launching Payra dev stack in a new Kitty window (3 tabs)..."
kitty --detach --session - <<EOF
new_tab payra-api
cd $REPO_ROOT/server
launch $USER_SHELL -c 'cargo run --bin payra; exec $USER_SHELL'

new_tab sms-scheduler
cd $REPO_ROOT/server
launch $USER_SHELL -c 'cargo run --bin sms_scheduler; exec $USER_SHELL'

new_tab payra-ui
cd $REPO_ROOT/ui
launch $USER_SHELL -c 'bun --bun run dev; exec $USER_SHELL'
EOF

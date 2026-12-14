#!/usr/bin/env bash
# Copy to /usr/local/sbin/payra-apply-deploy on the VPS:
#   sudo install -o root -g root -m 0755 deploy/native/payra-apply-deploy.sh /usr/local/sbin/payra-apply-deploy
#
# Allow the SSH deploy user (znyd) to run ONLY this script via /etc/sudoers.d/payra-deploy:
#   znyd ALL=(root) NOPASSWD: /usr/local/sbin/payra-apply-deploy
#   znyd ALL=(root) NOPASSWD: /usr/local/sbin/payra-apply-deploy --rollback

set -euo pipefail

readonly STAGING_DIR="/var/lib/payra-staging"
readonly BIN_DIR="/opt/payra/bin"
readonly BINARIES=(payra sms_scheduler migrate)

atomic_install() {
  local src="$1"
  local dst="$2"
  local tmp="${dst}.new"

  install -o root -g payra -m 0750 "$src" "$tmp"
  mv -f "$tmp" "$dst"
}

if [[ "${1:-}" == "--rollback" ]]; then
  if [[ $# -ne 1 ]]; then
    echo "Usage: $0 [--rollback]" >&2
    exit 2
  fi

  for bin in "${BINARIES[@]}"; do
    prev="${BIN_DIR}/${bin}.prev"
    if [[ ! -f "$prev" || -L "$prev" ]]; then
      echo "Missing previous binary for rollback: ${prev}" >&2
      exit 1
    fi
  done

  for bin in "${BINARIES[@]}"; do
    atomic_install "${BIN_DIR}/${bin}.prev" "${BIN_DIR}/${bin}"
  done

  systemctl restart payra.service payra-scheduler.service
  echo "Rolled back binaries and restarted payra.service + payra-scheduler.service."
  exit 0
fi

if [[ $# -ne 0 ]]; then
  echo "Usage: $0 [--rollback]" >&2
  exit 2
fi

for bin in "${BINARIES[@]}"; do
  staged="${STAGING_DIR}/${bin}"
  if [[ ! -f "$staged" || -L "$staged" ]]; then
    echo "Missing or invalid staged binary: ${staged}" >&2
    exit 1
  fi
done

for bin in "${BINARIES[@]}"; do
  staged="${STAGING_DIR}/${bin}"
  target="${BIN_DIR}/${bin}"

  if [[ -f "$target" && ! -L "$target" ]]; then
    atomic_install "$target" "${target}.prev"
  fi

  atomic_install "$staged" "$target"
  rm -f "$staged"
done

systemctl start payra-migrate.service
systemctl restart payra.service payra-scheduler.service
echo "Deployed new binaries, ran migrations, and restarted payra.service + payra-scheduler.service."

#!/bin/bash
# Run on the backup host so the relay server cannot remove older snapshots.
set -euo pipefail
umask 077
export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"

recipients="${KASA_RELAY_BACKUP_RECIPIENTS:-$HOME/.local/share/kasa-relay-backup/recipients.txt}"
if [[ ! -s "$recipients" ]]; then
    echo 'Relay backup encryption recipients are missing.' >&2
    exit 1
fi
if ! command -v age >/dev/null; then
    echo 'Relay backups require age.' >&2
    exit 1
fi
backup_dir="${KASA_RELAY_BACKUP_DIR:-$HOME/.local/share/kasa-relay-backups}"
mkdir -p -m 700 "$backup_dir"
cd -- "$backup_dir"
if [[ ! -O . || "$(/usr/bin/stat -f '%Lp' .)" != 700 ]]; then
    echo 'Backup directory must be owned by the current user and have mode 0700.' >&2
    exit 1
fi

tmp=$(mktemp "$PWD/.relay-snapshot.XXXXXX")
trap 'rm -f -- "${tmp:?}"' EXIT
ssh -T -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=15 -o ServerAliveCountMax=3 \
    "${KASANET_RELAY_SSH:-kasanet-relay}" 'bash -s' <<'REMOTE' | age -R "$recipients" > "$tmp"
set -euo pipefail
dir=$(sudo -n -u kasa-relay mktemp -d /var/lib/kasa-relay/.snapshot.XXXXXX)
case "$dir" in /var/lib/kasa-relay/.snapshot.??????) ;; *) exit 1 ;; esac
trap 'sudo -n -u kasa-relay rm -f -- "${dir:?}/relay.sqlite3"; sudo -n -u kasa-relay rmdir -- "${dir:?}"' EXIT
sudo -n -u kasa-relay /usr/local/bin/kasa-relay database backup \
    --database /var/lib/kasa-relay/relay.sqlite3 --to "$dir/relay.sqlite3"
sudo -n -u kasa-relay cat "$dir/relay.sqlite3"
REMOTE

stamp=$(date -u +%Y%m%dT%H%M%SZ)
snapshot="$PWD/relay-$stamp.sqlite3.age"
ln -- "$tmp" "$snapshot"
find "$PWD" -maxdepth 1 -type f \( \
    -name 'relay-????????T??????Z.sqlite3.age' -o -name 'pre-sqlite-??????.tar.gz.age' \
    \) -mtime +29 -delete
echo "Relay backup saved to $snapshot"

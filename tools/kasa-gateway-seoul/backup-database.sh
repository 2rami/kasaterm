#!/bin/bash
# Run on the backup host so the relay server cannot remove older snapshots.
set -euo pipefail
umask 077

recipients="${KASA_RELAY_BACKUP_RECIPIENTS:-$HOME/.local/share/kasa-relay-backup/recipients.txt}"
if [[ ! -s "$recipients" ]]; then
    echo "Relay backup encryption recipients are missing." >&2
    exit 1
fi
keys=()
while read -r key || [[ -n "$key" ]]; do
    [[ -z "$key" || "$key" == \#* ]] && continue
    # The keys become words of a remote command line.
    if [[ ! "$key" =~ ^age1[0-9a-z]+$ ]]; then
        echo "Relay backup recipients must be age1 public keys." >&2
        exit 1
    fi
    keys+=("$key")
done < "$recipients"
if [[ ${#keys[@]} -eq 0 ]]; then
    echo "Relay backup encryption recipients are missing." >&2
    exit 1
fi
backup_dir="${KASA_RELAY_BACKUP_DIR:-$HOME/.local/share/kasa-relay-backups}"
mkdir -p -m 700 "$backup_dir"
cd -- "$backup_dir"
if [[ ! -O . || "$(/usr/bin/stat -f "%Lp" .)" != 700 ]]; then
    echo "Backup directory must be owned by the current user and have mode 0700." >&2
    exit 1
fi

tmp=$(mktemp "$PWD/.relay-snapshot.XXXXXX")
trap "rm -f -- \"\${tmp:?}\"" EXIT

# The server encrypts, so neither the connection nor this host ever carries plaintext.
pull() {
    ssh -T -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=15 -o ServerAliveCountMax=3 \
        "${KASANET_RELAY_SSH:-kasanet-relay}" bash -s -- "${keys[@]}" <<"REMOTE"
set -euo pipefail
if ! command -v age >/dev/null; then
    echo "The relay server needs age." >&2
    exit 1
fi
to=()
for key in "$@"; do to+=(-r "$key"); done
# Memory only: a snapshot left behind by a crash must not survive on disk.
dir=$(sudo -n -u kasa-relay mktemp -d /dev/shm/kasa-relay-snapshot.XXXXXX)
case "$dir" in /dev/shm/kasa-relay-snapshot.??????) ;; *) exit 1 ;; esac
trap "sudo -n -u kasa-relay rm -rf -- \"\${dir:?}\"" EXIT
trap "exit 1" HUP INT TERM
sudo -n -u kasa-relay /usr/local/bin/kasa-relay database backup \
    --database /var/lib/kasa-relay/relay.sqlite3 --to "$dir/relay.sqlite3" </dev/null >&2
sudo -n -u kasa-relay cat "$dir/relay.sqlite3" </dev/null | age "${to[@]}"
REMOTE
}

# A laptop runs the missed job on wake, before its network is back.
attempt=1
until pull > "$tmp"; do
    if (( attempt++ >= 5 )); then
        echo "Relay backup failed." >&2
        exit 1
    fi
    sleep 60
done
if [[ "$(head -n 1 "$tmp")" != "age-encryption.org/v1" ]]; then
    echo "The relay server did not send an encrypted snapshot." >&2
    exit 1
fi

stamp=$(date -u +%Y%m%dT%H%M%SZ)
snapshot="$PWD/relay-$stamp.sqlite3.age"
ln -- "$tmp" "$snapshot"
find "$PWD" -maxdepth 1 -type f \( \
    -name "relay-????????T??????Z.sqlite3.age" -o -name "pre-sqlite-??????.tar.gz.age" \
    \) -mtime +29 -delete
echo "Relay backup saved to $snapshot"

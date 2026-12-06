#!/usr/bin/env bash
# End to end check used by CI on every platform.
# Usage: bash scripts/smoke.sh path/to/scant
set -euo pipefail
BIN="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
T="$(mktemp -d)"
cleanup() { (cd "$T" && "$BIN" --daemon-stop=. >/dev/null 2>&1 || true); }
trap cleanup EXIT
cd "$T"
mkdir -p src/a src/b
for i in $(seq 1 80); do echo "fn item_$i() { let marker = $i; }" > "src/a/f$i.rs"; done
echo "pub fn unique_needle_xyz() {}" > src/b/needle.rs

step() { echo "== $*"; }
step "plain search"
"$BIN" unique_needle_xyz . | grep -q needle.rs
step "no match exits 1"
if "$BIN" zzqqnotthere . >/dev/null; then echo "expected exit 1"; exit 1; fi
step "build index"
sleep 3
"$BIN" --build-index=. | grep -q indexed
step "indexed search"
"$BIN" unique_needle_xyz . | grep -q needle.rs
step "daemon search"
"$BIN" --daemon=. | grep -q daemon
"$BIN" unique_needle_xyz . | grep -q needle.rs
step "new file seen by daemon"
echo "fresh added_later_marker" > src/b/new.rs
sleep 2
"$BIN" added_later_marker . | grep -q new.rs
step "edit seen by daemon"
echo "appended edited_later_marker" >> src/b/needle.rs
sleep 2
"$BIN" edited_later_marker . | grep -q needle.rs
step "stop daemon"
"$BIN" --daemon-stop=. | grep -q stopped
step "edit made while no daemon ran is seen after restart"
echo "offline offline_edit_marker" >> src/a/f1.rs
"$BIN" --daemon=. >/dev/null
"$BIN" offline_edit_marker . | grep -q f1.rs
"$BIN" --daemon-stop=. >/dev/null
step "skill install"
"$BIN" --install-skill=skills | grep -q installed
test -f skills/scant/SKILL.md
echo "smoke ok"

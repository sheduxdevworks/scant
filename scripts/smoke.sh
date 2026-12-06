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
step "automatic cache: built in the background, then used"
rm -rf .scant
C="$(mktemp -d)"
export SCANT_CACHE_DIR="$C" SCANT_CACHE_MIN_FILES=10
"$BIN" cache_marker_none . >/dev/null || true
for _ in $(seq 1 100); do
  if find "$C" -name sig.bin | grep -q . && ! find "$C" -name build.lock | grep -q .; then break; fi
  sleep 0.1
done
find "$C" -name sig.bin | grep -q .
out="$(SCANT_CACHE_TRACE=1 "$BIN" unique_needle_xyz . 2>&1)"
echo "$out" | grep -q "cache: warm"
"$BIN" unique_needle_xyz . | grep -q needle.rs
step "cache sees an edit, a new file and a deletion"
echo "cache_edit_marker" >> src/a/f2.rs
echo "cache_new_marker" > src/b/cache_new.rs
rm src/a/f3.rs
"$BIN" cache_edit_marker . | grep -q f2.rs
"$BIN" cache_new_marker . | grep -q cache_new.rs
if "$BIN" -l "marker = 3;" . | grep -q "f3.rs"; then echo "deleted file reported"; exit 1; fi
step "cache off"
out="$(SCANT_NO_CACHE=1 SCANT_CACHE_TRACE=1 "$BIN" unique_needle_xyz . 2>&1)"
if echo "$out" | grep -q "cache: warm"; then echo "cache used while off"; exit 1; fi
unset SCANT_CACHE_DIR SCANT_CACHE_MIN_FILES
rm -rf "$C"
step "a reader that stops early is not a crash"
"$BIN" item . | head -1 >/dev/null
step "skill install"
"$BIN" --install-skill=skills | grep -q installed
echo "== hook"
"$BIN" --install-hook=hook/settings.json | grep -q installed
grep -q -- "--hook" hook/settings.json
echo '{"tool_name":"Bash","cwd":".","tool_input":{"command":"grep -rn needle ."}}' | "$BIN" --hook | grep -q '"deny"'
if echo '{"tool_name":"Bash","cwd":".","tool_input":{"command":"ls | grep needle"}}' | "$BIN" --hook | grep -q deny; then echo "piped grep denied"; exit 1; fi
"$BIN" --uninstall-hook=hook/settings.json | grep -q removed
test -f skills/scant/SKILL.md
echo "smoke ok"

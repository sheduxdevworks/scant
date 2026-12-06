#!/bin/sh
# scant installer for Linux and macOS.
#   curl -fsSL https://sheduxdevworks.github.io/scant/install.sh | sh
# Options (environment variables):
#   SCANT_VERSION      version without the v, default is the latest release
#   SCANT_INSTALL_DIR  where to put the binary, default ~/.local/bin
#   SCANT_SKILL=1      also install the agent skill for Claude Code
#   SCANT_HOOK=1       also install the Claude Code hook (grep and rg go to scant)
set -eu

REPO="sheduxdevworks/scant"
VERSION="${SCANT_VERSION:-latest}"
DEST="${SCANT_INSTALL_DIR:-$HOME/.local/bin}"

if [ -t 1 ]; then B="$(printf '\033[1m')"; D="$(printf '\033[2m')"; G="$(printf '\033[32m')"; R="$(printf '\033[31m')"; N="$(printf '\033[0m')"; else B=""; D=""; G=""; R=""; N=""; fi
say() { printf '%s\n' "$*"; }
fail() { printf '%s%s%s\n' "$R" "error  $*" "$N" >&2; exit 1; }
step() { printf '%s%s%s %s\n' "$D" "$1" "$N" "$2"; }

case "$(uname -s)" in
  Linux) os="unknown-linux-musl" ;;
  Darwin) os="apple-darwin" ;;
  MINGW*|MSYS*|CYGWIN*) fail "this is Windows, use install.ps1 instead: irm https://sheduxdevworks.github.io/scant/install.ps1 | iex" ;;
  *) fail "unsupported system $(uname -s)" ;;
esac
case "$(uname -m)" in
  x86_64|amd64) arch="x86_64" ;;
  arm64|aarch64) arch="aarch64" ;;
  *) fail "unsupported CPU $(uname -m)" ;;
esac
target="$arch-$os"
asset="scant-$target.tar.gz"
if [ "$VERSION" = "latest" ]; then base="https://github.com/$REPO/releases/latest/download"; else base="https://github.com/$REPO/releases/download/v$VERSION"; fi

if command -v curl >/dev/null 2>&1; then get() { curl -fsSL "$1" -o "$2"; }
elif command -v wget >/dev/null 2>&1; then get() { wget -qO "$2" "$1"; }
else fail "need curl or wget"; fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

say "$B""scant installer""$N"
step "target  " "$target"
step "download" "$asset"
get "$base/$asset" "$tmp/$asset" || fail "download failed, is there a release for $target?"
get "$base/SHA256SUMS" "$tmp/SHA256SUMS" || fail "could not download SHA256SUMS"

step "verify  " "sha256"
want="$(grep " $asset\$" "$tmp/SHA256SUMS" | cut -d' ' -f1)"
[ -n "$want" ] || fail "no checksum for $asset"
if command -v sha256sum >/dev/null 2>&1; then have="$(sha256sum "$tmp/$asset" | cut -d' ' -f1)"
elif command -v shasum >/dev/null 2>&1; then have="$(shasum -a 256 "$tmp/$asset" | cut -d' ' -f1)"
else fail "need sha256sum or shasum to verify the download"; fi
[ "$want" = "$have" ] || fail "checksum mismatch, refusing to install"

step "install " "$DEST/scant"
tar xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$DEST"
cp "$tmp/scant-$target/scant" "$DEST/scant"
chmod 755 "$DEST/scant"

if [ "${SCANT_SKILL:-0}" = "1" ]; then
  step "skill   " "installing agent skill"
  "$DEST/scant" --install-skill
fi
if [ "${SCANT_HOOK:-0}" = "1" ]; then
  step "hook    " "installing Claude Code hook"
  "$DEST/scant" --install-hook
fi

say "$G""installed""$N" "$("$DEST/scant" --version)"
case ":$PATH:" in
  *":$DEST:"*) ;;
  *) say "add it to your PATH:  export PATH=\"$DEST:\$PATH\"" ;;
esac
say "next:  scant --help   (agent skill: scant --install-skill)"

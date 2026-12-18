#!/usr/bin/env bash
# Clone/refresh the pinned storytold/craft-i18n checkout (third_party/craft-i18n).
#
# Since 0.7.4 the upstream app embeds no translation tables of its own: the interface
# translations live in storytold/craft-i18n, pinned by the craft-i18n.rev file at the
# repo root (mirrors upstream's craft-i18n.rev). scripts/gen_i18n_tsv.py merges this
# checkout with the HM-specific dictionaries into locales/<locale>/{texturecraft,common}.tsv,
# which the build embeds via CRAFT_I18N_DIR=$ROOT.
#
# Needs network access to GitHub; if the machine requires a proxy, export it first:
#   export https_proxy=http://192.168.31.250:9090 http_proxy=http://192.168.31.250:9090
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REV="$(tr -d ' \t\r\n' < "$ROOT/craft-i18n.rev")"
URL="https://github.com/storytold/craft-i18n.git"
DEST="$ROOT/third_party/craft-i18n"

if [[ -d "$DEST/.git" ]]; then
  git -C "$DEST" fetch --quiet origin
  git -C "$DEST" fetch --quiet origin "$REV" 2>/dev/null || true
  git -C "$DEST" checkout --quiet "$REV"
else
  git clone --quiet "$URL" "$DEST"
  git -C "$DEST" checkout --quiet "$REV"
fi
echo "craft-i18n at $(git -C "$DEST" rev-parse HEAD) (pinned: $REV)"
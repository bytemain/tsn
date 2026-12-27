#!/usr/bin/env bash
# Sync static site assets in site/ from the repository's canonical files.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$ROOT/site/assets"
# pi.sh fetches the latest release itself. Only refresh these two files when
# reviewing a change to the installer in a local typenoon/pi-tsn checkout.
if [[ -n "${PI_TSN_DIR:-}" ]]; then
  cp "$PI_TSN_DIR/install.sh" "$ROOT/site/pi.sh"
  cp "$PI_TSN_DIR/LICENSE" "$ROOT/site/pi-tsn-LICENSE.txt"
fi
cp "$ROOT/install.sh" "$ROOT/site/install.sh"
cp "$ROOT/docs/llms.txt" "$ROOT/site/llms.txt"
cp "$ROOT/skills/tsn/SKILL.md" "$ROOT/site/SKILL.md"
cp "$ROOT/skills/tsn/SKILL.md" "$ROOT/site/skill.md"
cp "$ROOT/docs/assets/logo.svg" "$ROOT/site/favicon.svg"
cp "$ROOT/docs/assets/"*.svg "$ROOT/site/assets/"
if command -v rsvg-convert >/dev/null 2>&1; then
  rsvg-convert -w 1200 "$ROOT/docs/assets/hero-banner-dark.svg" -o "$ROOT/site/assets/og-card.png"
fi
echo "[sync-site] Synced install.sh, llms.txt, SKILL.md, skill.md, favicon.svg, og-card.png, and SVG charts into site/"

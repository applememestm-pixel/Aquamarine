#!/usr/bin/env bash
# Compile the supplied sprite sheets for the client only.
set -eu
cd "$(dirname "$0")/.."
dst=crates/aqua-client-ui/ui/public
tmp=$(mktemp -d)
magick brand/wave.png -crop 298x298+363+75 +repage "$tmp/icon.png"
for pair in pearl:282+37 tide:571+37 crystal:282+301 bubbles:571+301; do
  magick brand/variants.png -crop "162x162+${pair#*:}" +repage -resize 256x256 -alpha set \( +clone -alpha transparent -fill white -draw 'roundrectangle 0,0 255,255 52,52' \) -compose DstIn -composite "$dst/${pair%:*}.webp"
done
magick brand/notification.png -crop 202x202+411+126 +repage -channel G -separate +channel -level 25%,75% "$tmp/mask.png"
magick -size 202x202 xc:'#83e7dc' "$tmp/mask.png" -compose CopyOpacity -composite "$dst/wave.png"
python3 tools/brand_icons.py "$tmp/icon.png" --messenger

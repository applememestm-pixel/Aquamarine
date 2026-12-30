#!/usr/bin/env bash
# Optional AppImage/raw-binary integration. The user chooses the executable;
# only --make-default changes the default URI handler.
set -euo pipefail
if [[ $# -lt 1 || $# -gt 2 ]]; then echo "Usage: $0 /absolute/path/to/Aquamarine.AppImage [--make-default]" >&2; exit 2; fi
exe=$(realpath -- "$1")
[[ -f "$exe" && -x "$exe" ]] || { echo "Executable not found" >&2; exit 2; }
[[ "$exe" != *$'\n'* && "$exe" != *$'\r'* && "$exe" != *'%'* && "$exe" != *'"'* && "$exe" != *'\'* && "$exe" != *'$'* && "$exe" != *'`'* ]] || { echo "Unsupported path characters" >&2; exit 2; }
[[ $# -eq 1 || "$2" == "--make-default" ]] || exit 2
dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p -- "$dir"
cat > "$dir/aquamarine-profile-links.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Aquamarine
Exec="$exe" %u
Terminal=false
NoDisplay=true
MimeType=x-scheme-handler/aqua;
DESKTOP
command -v desktop-file-validate >/dev/null && desktop-file-validate "$dir/aquamarine-profile-links.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$dir"
if [[ $# -eq 2 ]]; then xdg-mime default aquamarine-profile-links.desktop x-scheme-handler/aqua; fi
echo "Registered Aquamarine profile URI handler; your existing defaults are unchanged unless --make-default was passed."

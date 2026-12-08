#!/bin/sh
# Ghoul Cyber - one-command installer for Linux.
# Builds the theme for this screen and installs it into rEFInd (installing
# rEFInd and missing packages if needed). Extra arguments are passed on, e.g.
#   ./install-linux.sh --theme night-city
#   ./install-linux.sh --dry-run
# Release archive: runs build_and_deploy_theme next to this file (no Python needed).
# Source checkout without that program: runs build_and_deploy_theme.py with Python 3.9+.
# The script folder is not entered: relative paths in the arguments keep
# meaning what the caller typed.
self=$(readlink -f -- "$0" 2>/dev/null || printf '%s' "$0")
dir=$(cd -- "$(dirname -- "$self")" && pwd) || exit 1

if [ -f "$dir/build_and_deploy_theme" ]; then
    if [ ! -x "$dir/build_and_deploy_theme" ]; then
        echo "$dir/build_and_deploy_theme is not executable. Run:"
        echo "  chmod +x '$dir/build_and_deploy_theme'"
        exit 1
    fi
    exec "$dir/build_and_deploy_theme" "$@"
fi

for candidate in python3 python; do
    if command -v "$candidate" >/dev/null 2>&1 &&
        "$candidate" -c 'import sys; sys.exit(sys.version_info < (3, 9))' 2>/dev/null; then
        exec "$candidate" "$dir/build_and_deploy_theme.py" "$@"
    fi
done

echo "Python 3.9+ is missing. Install it first, for example:"
echo "  Arch/CachyOS:   sudo pacman -S python"
echo "  Debian/Ubuntu:  sudo apt install python3"
echo "  Fedora:         sudo dnf install python3"
echo "  openSUSE:       sudo zypper install python3"
exit 1

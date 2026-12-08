#!/bin/sh
# Builds ghoul-cyber_<version>_amd64.deb from the Linux program archive (same files as the tarball).
#   sh packaging/linux/build-deb.sh v3.0.0 out/ghoul-cyber-program-v3.0.0-linux-x86_64.tar.gz out
# Needs only dpkg-deb, tar and sh. Layout: /usr/lib/ghoul-cyber (program and data, as in the
# tarball), /usr/bin/ghoul-cyber (packaging/linux/ghoul-cyber), /usr/share/doc/ghoul-cyber.
set -eu
[ $# -eq 3 ] || { echo "usage: $0 <version, e.g. v3.0.0> <program .tar.gz> <output folder>" >&2; exit 2; }
version=${1#v}
archive=$2
out=$3
here=$(cd -- "$(dirname -- "$0")" && pwd)

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
chmod 0755 "$stage"
mkdir -p "$stage/usr/lib/ghoul-cyber" "$stage/usr/bin" "$stage/usr/share/doc/ghoul-cyber" "$stage/DEBIAN"
tar -xzf "$archive" -C "$stage/usr/lib/ghoul-cyber" --strip-components=1 --no-same-owner
rm -f "$stage/usr/lib/ghoul-cyber/install-linux.sh"   # the tarball's launcher: the .deb has /usr/bin/ghoul-cyber
install -m 0755 "$here/ghoul-cyber" "$stage/usr/bin/ghoul-cyber"
for doc in README.md README.pl.md; do
    mv "$stage/usr/lib/ghoul-cyber/$doc" "$stage/usr/share/doc/ghoul-cyber/$doc"
done
mv "$stage/usr/lib/ghoul-cyber/LICENSE" "$stage/usr/share/doc/ghoul-cyber/copyright"

cat > "$stage/DEBIAN/control" <<EOF
Package: ghoul-cyber
Version: $version
Architecture: amd64
Section: utils
Priority: optional
Maintainer: Dismonder
Homepage: https://github.com/Dismonder/refind-theme-ghoul-cyber
Depends: libc6 (>= 2.35)
Description: Ghoul Cyber theme builder and installer for the rEFInd boot manager
 Builds the Ghoul Cyber theme for this screen and installs it into rEFInd.
 Run "ghoul-cyber --help" for the options; the built theme goes to
 ~/.cache/ghoul-cyber/ghoul-cyber unless --output-dir is given.
EOF

mkdir -p "$out"
dpkg-deb --root-owner-group -Zxz -z3 --build "$stage" "$out/ghoul-cyber_${version}_amd64.deb"

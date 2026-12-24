#!/bin/bash
# Copyright (C) 2026 PierrunoYT
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds target/installer/ferrium.deb for Debian, Ubuntu and systems based on them. Needs Rust,
# dpkg-dev and the libraries listed in the README. The package runs on the release it was built on and
# later ones.

set -euo pipefail
cd "$(dirname "$0")/../.."

# Names the target and folder, so that no Cargo setting puts the program elsewhere and leaves an old one here.
target=$(rustc -vV | sed -n 's/^host: //p')
cargo build --release --locked --target "$target" --target-dir target
version=$(cargo pkgid --locked | sed 's/.*[#@]//')
architecture=$(dpkg --print-architecture)

output=target/installer
package=$output/package
rm -rf "$package"
install -D "target/$target/release/ferrium" "$package/usr/bin/ferrium"
install -Dm644 installer/linux/ferrium.desktop "$package/usr/share/applications/ferrium.desktop"
install -Dm644 assets/logo.svg "$package/usr/share/icons/hicolor/scalable/apps/ferrium.svg"
install -Dm644 -t "$package/usr/share/doc/ferrium" LICENSE LICENSE-EXCEPTION.md THIRD-PARTY-LICENSES.txt
install -Dm644 installer/linux/apparmor "$package/usr/share/ferrium/apparmor"
cat > "$package/usr/share/doc/ferrium/copyright" <<END
Copyright (C) 2026 PierrunoYT
License: GPL-3.0-or-later with an additional permission, see LICENSE and LICENSE-EXCEPTION.md.
Source: https://github.com/PierrunoYT/ferrium-browser

THIRD-PARTY-LICENSES.txt lists the other software in this package.
END

# dpkg-shlibdeps reads the required libraries from the program, but insists on a source package.
mkdir -p "$package/debian"
echo "Source: ferrium" > "$package/debian/control"
depends=$(cd "$package" && dpkg-shlibdeps -O usr/bin/ferrium | sed -n 's/^shlibs:Depends=//p')
rm -r "$package/debian"

mkdir "$package/DEBIAN"
cat > "$package/DEBIAN/control" <<END
Package: ferrium
Version: $version
Architecture: $architecture
Maintainer: PierrunoYT <pierrebruno@hotmail.ch>
Installed-Size: $(du -sk "$package/usr" | cut -f1)
Depends: $depends, bubblewrap, curl, xdg-dbus-proxy
Recommends: gstreamer1.0-plugins-good, gstreamer1.0-libav
Suggests: geoclue-2.0
Section: web
Priority: optional
Homepage: https://github.com/PierrunoYT/ferrium-browser
Description: small, simple web browser
 Ferrium is a web browser with tabs and one box for addresses and searches. It
 is built in Rust and displays pages with WebKitGTK.
END

# Older versions of AppArmor do not know this kind of profile and do not need it. The trigger installs it
# when an upgrade of the system brings a newer one.
echo "interest-noawait /etc/apparmor.d/abi/4.0" > "$package/DEBIAN/triggers"
cat > "$package/DEBIAN/postinst" <<'END'
#!/bin/sh
set -e
profile=/etc/apparmor.d/ferrium
# What the package put there last. Any other profile belongs to the user and stays as it is.
installed=/var/lib/ferrium/apparmor
case "$1" in
    configure | triggered) ;;
    *) exit 0 ;;
esac
[ -e /etc/apparmor.d/abi/4.0 ] || exit 0
if [ -e "$profile" ]; then
    cmp -s "$profile" "$installed" || exit 0
elif [ -e "$installed" ]; then
    exit 0
fi
mkdir -p /var/lib/ferrium
cp /usr/share/ferrium/apparmor "$profile"
cp /usr/share/ferrium/apparmor "$installed"
# During an upgrade of the system, the old kernel may refuse it. The next start loads it.
if aa-enabled --quiet 2>/dev/null; then
    apparmor_parser --replace "$profile" || echo "ferrium: restart to load the AppArmor profile" >&2
fi
END
cat > "$package/DEBIAN/postrm" <<'END'
#!/bin/sh
set -e
profile=/etc/apparmor.d/ferrium
installed=/var/lib/ferrium/apparmor
case "$1" in
    remove | purge) ;;
    *) exit 0 ;;
esac
if cmp -s "$profile" "$installed"; then
    if aa-enabled --quiet 2>/dev/null; then
        apparmor_parser --remove "$profile" || true
    fi
    rm "$profile"
fi
rm -rf /var/lib/ferrium
END

chmod -R u=rwX,go=rX "$package"
chmod 755 "$package/DEBIAN/postinst" "$package/DEBIAN/postrm"
dpkg-deb --build --root-owner-group "$package" "$output/ferrium.deb"
rm -r "$package"

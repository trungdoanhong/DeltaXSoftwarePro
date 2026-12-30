#!/bin/sh
# Run as root on Raspberry Pi OS Bookworm using the extracted package.
set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH
cd "$(dirname "$0")"
test "$(id -u)" = 0
sha256sum --check --quiet SHA256SUMS
systemctl is-active --quiet NetworkManager
nmcli -g GENERAL.TYPE device show wlan0 | grep -qx wifi
python3 -I -B -c 'import ctypes, dbus; ctypes.CDLL("libsodium.so.23")'
dnsmasq --test --conf-file="$PWD/dnsmasq.conf"
nft -c -f guard.nft
systemd-analyze verify "$PWD/deltax-wifi.service"
dest=/usr/local/lib/deltax-wifi
install -d -m 755 "$dest"
install -o root -g root -m 644 index.html portal.js portal.css guard.nft dnsmasq.conf \
    portal.py manager.py sodium.js sodium-wrappers.js libsodium.LICENSE wrappers.LICENSE "$dest/"
install -o root -g root -m 644 deltax-wifi.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable deltax-wifi.service
systemctl restart deltax-wifi.service
sleep 3
systemctl is-active deltax-wifi.service
systemctl is-enabled deltax-wifi.service

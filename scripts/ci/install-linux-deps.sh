#!/usr/bin/env bash
set -euo pipefail

apt_options=(
  -o Acquire::Retries=1
  -o Acquire::http::Timeout=15
  -o Acquire::https::Timeout=15
  -o APT::Update::Error-Mode=any
)
install_args=(
  install -y --no-install-recommends
  build-essential pkg-config file libssl-dev libxdo-dev
  libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev
  patchelf libudev-dev libclang-dev
)

# A busy mirror can keep sending a few bytes and never hit APT's idle timeout.
# Bound both network phases separately so a timeout can never interrupt dpkg.
fetch_packages() {
  sudo timeout --kill-after=10s 90s apt-get "${apt_options[@]}" update &&
    sudo timeout --kill-after=10s 120s apt-get "${apt_options[@]}" --download-only "${install_args[@]}"
}

if ! fetch_packages; then
  echo "::warning::APT fetch failed or timed out. Retrying with archive.ubuntu.com instead of Azure."
  sources=$(mktemp -d)
  trap 'rm -rf "$sources"' EXIT
  mkdir "$sources/sources.list.d"
  : > "$sources/sources.list"
  # Preserve suites, components and signing options in both APT source formats.
  for file in /etc/apt/sources.list /etc/apt/sources.list.d/*.{list,sources}; do
    [[ -f "$file" ]] || continue
    sed 's|://azure\.archive\.ubuntu\.com/|://archive.ubuntu.com/|g' "$file" > "$sources/${file#/etc/apt/}"
  done
  apt_options+=(
    -o "Dir::Etc::sourcelist=$sources/sources.list"
    -o "Dir::Etc::sourceparts=$sources/sources.list.d"
  )
  fetch_packages
fi

sudo apt-get "${apt_options[@]}" --no-download "${install_args[@]}"

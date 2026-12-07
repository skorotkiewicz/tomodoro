#!/usr/bin/env bash
set -euo pipefail

package_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
version=${1:?Usage: publish-aur.sh vMAJOR.MINOR.PATCH}
pkgver=$(awk '$1 == "pkgver" { print $3; exit }' "$package_dir/.SRCINFO")
if [[ -z "$pkgver" || "$version" != "v$pkgver" ]]; then
  echo "Release tag $version does not match the package version ($pkgver)." >&2
  exit 1
fi
workdir=$(mktemp -d)
trap 'rm -rf -- "$workdir"' EXIT
repo="$workdir/tomodoro-bin"

git clone ssh://aur@aur.archlinux.org/tomodoro-bin.git "$repo"
if [[ -f "$repo/.SRCINFO" ]]; then
  current=$(awk '$1 == "pkgver" { print $3; exit }' "$repo/.SRCINFO")
  if (( $(vercmp "$pkgver" "$current") < 0 )); then
    echo "Skipping $version because the AUR already has $current."
    exit 0
  fi
fi
files=(PKGBUILD .SRCINFO LICENSE com.tomodoro.desktop.desktop com.tomodoro.desktop.svg)
for file in "${files[@]}"; do
  cp -L -- "$package_dir/$file" "$repo/$file"
done
git -C "$repo" add -- "${files[@]}"
if git -C "$repo" diff --cached --quiet; then
  echo "AUR package is already up to date."
  exit 0
fi
git -C "$repo" commit -m "Update Tomodoro to $version"
git -C "$repo" push origin HEAD:master

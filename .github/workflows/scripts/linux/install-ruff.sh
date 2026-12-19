#!/bin/sh
set -eu

# Intentionally maintained directly here rather than in a central version
# manifest or staleness check; see docs/content/development/design-decisions.md.
version=0.17.6
target=x86_64-unknown-linux-gnu
archive="ruff-${target}.tar.gz"
sha256=94b33791f48cd54ab35ad673a443a5c001d3e6d87effeaba9899070b700d45f3
url="https://github.com/astral-sh/ruff/releases/download/${version}/${archive}"
if [ "$#" -eq 1 ] && [ "$1" = --local ]; then
    bin="$HOME/.local/bin"
    mkdir -p "$bin"
    install_dir=$(mktemp -d "$bin/.ruff.XXXXXXXX")
    trap 'rm -f "$install_dir/$archive" "$install_dir/ruff"; rmdir "$install_dir"' EXIT
elif [ "$#" -eq 0 ]; then
    : "${GITHUB_PATH:?Use --local outside GitHub Actions}"
    install_dir=$(mktemp -d)
else
    echo "Usage: $0 [--local]" >&2
    exit 2
fi

curl --fail --location --retry 3 "$url" -o "$install_dir/$archive"
printf '%s  %s\n' "$sha256" "$install_dir/$archive" | sha256sum --check -
tar -xzf "$install_dir/$archive" --strip-components=1 -C "$install_dir" "ruff-${target}/ruff"
if [ "$#" -eq 1 ]; then
    ln -T "$install_dir/ruff" "$bin/ruff"
    printf 'Installed Ruff %s in %s; ensure it is on PATH.\n' "$version" "$bin"
else
    printf '%s\n' "$install_dir" >> "$GITHUB_PATH"
fi

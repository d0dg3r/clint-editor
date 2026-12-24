#!/usr/bin/env bash
# Prints the version to package: CLINT_VERSION if set (a leading "v" is dropped), else the
# one in Cargo.toml.
set -euo pipefail
cd "$(dirname "$0")/.."
version=${CLINT_VERSION:-$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)}
version=${version#v}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9a-z.]+)?$ ]] || { echo "not a version: '$version'" >&2; exit 1; }
echo "$version"

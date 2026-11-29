#!/usr/bin/env bash
# Print the CHANGELOG.md section for one version, such as `2.2.5` or `v2.2.5`, without its
# heading. Fails when the section is missing or empty, so a release can't go out without notes.
set -euo pipefail
version=${1#v}
file=${2:-CHANGELOG.md}
notes=$(awk -v v="$version" '
  /^## / {
    h = $0; sub(/^## +/, "", h); sub(/^\[/, "", h); sub(/^v/, "", h)
    split(h, w, /[] \t]/)
    if (found) exit
    found = (w[1] == v)
    next
  }
  found { print }
' "$file" | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}')
if [[ -z "${notes//[[:space:]]/}" ]]; then
  echo "CHANGELOG.md has no notes for $version. Add a \"## $version\" section listing the changes." >&2
  exit 1
fi
printf '%s\n' "$notes"

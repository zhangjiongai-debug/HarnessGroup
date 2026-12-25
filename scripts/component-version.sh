#!/usr/bin/env bash
# VERSION pins major.minor (automatic patch) or an explicit major.minor.patch.
set -euo pipefail
cd "$(dirname "$0")/.."
component=$1
base=$2
[[ $component =~ ^(server|control|worker|macos)$ && $base =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]] || exit 2
prefix="$component-v$base."
version=$base
if [[ $base != *.*.* ]]; then
    tags=$(git tag -l --sort=-version:refname "$prefix*")
    version="$base.0"
    for tag in $tags; do
        patch=${tag#"$prefix"}
        [[ $patch =~ ^[0-9]+$ ]] || continue
        if [[ $(git rev-parse "$tag^{commit}") == $(git rev-parse HEAD) ]]; then
            version="$base.$patch" # Retry the same release.
        else
            version="$base.$((10#$patch + 1))"
        fi
        break
    done
fi
tag="$component-v$version"
if git show-ref --verify --quiet "refs/tags/$tag" && [[ $(git rev-parse "$tag^{commit}") != $(git rev-parse HEAD) ]]; then
    echo "Refusing to replace $tag from a different commit" >&2
    exit 1
fi
printf '%s\n' "$version"

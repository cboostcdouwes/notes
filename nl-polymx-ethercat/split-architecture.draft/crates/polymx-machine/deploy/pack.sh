#!/bin/bash
# Builds the image and puts everything the machine's PC needs into a new directory.
#   deploy/pack.sh <directory>        JOBS=4 limits the build on a computer that is in use
set -euo pipefail
(( $# == 1 )) || { echo "usage: $0 <directory>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
mkdir "$1"
image=$(sed -n 's/^    image: //p' "$here/compose.yaml" | sort -u)
docker build --file "$here/Dockerfile" --build-arg JOBS="${JOBS:-}" --tag "$image" "$here/../../.."
docker run --rm "$image" cat /app/machine.toml > "$1/machine.toml"
docker save "$image" | gzip > "$1/image.tar.gz"
cp "$here/compose.yaml" "$here/README.md" "$1/"
ls -lh "$1"

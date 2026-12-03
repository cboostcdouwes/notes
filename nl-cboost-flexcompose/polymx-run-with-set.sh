#!/bin/bash
# Runs a PolyMX QC release on the cell with the planner's precomputed motions from a handoff folder, which stay out of
# the release (and out of git). For the first cycle tests, until the precomputed motions get a process of their own.
#
#   polymx-run-with-set.sh <release folder> <handoff folder> [NAME:=VALUE ...]
#
# <release folder> is an installed release (its images loaded, e.g. releases/release-v0.1.0-rc2). <handoff folder> is
# Jacob's handoff as unpacked: bundle/ (the precomputed motions), bundle.env (their hashes) and input-stacks.json.
# The release's own launch line runs, with these added after it (a later NAME:=VALUE wins):
#   - the precomputed motions, commissioned in this release's image, and their five hashes;
#   - the handoff's input-stacks.json, which belongs to them;
#   - slow speeds: the app's first-run values (prepared_trial.py), until the cell has run the precomputed motions;
#   - the extra NAME:=VALUE arguments given here, e.g. to run faster later.
# Commissioning gives new capsule and commissioning hashes each time, so it happens once per release image and
# precomputed motions, in commissioned/<image id>-<artifact> next to the release folders, and is reused after that.
# The stack runs in the foreground: Ctrl-C stops it (SIGINT, as stop.sh would).
set -euo pipefail

if [ $# -lt 2 ]; then
  echo "usage: $0 <release folder> <handoff folder> [NAME:=VALUE ...]" >&2
  exit 2
fi
release=$(cd "$1" && pwd -P)
handoff=$(cd "$2" && pwd -P)
shift 2
compose=(docker compose --project-directory "$release" -f "$release/compose.release.yaml")

# Only one stack may drive the cell: refuse while a release (all share one Compose project) or the old kit runs.
project=$("${compose[@]}" config --format json | python3 -c 'import json, sys; print(json.load(sys.stdin)["name"])')
running=$({ docker ps --filter "label=com.docker.compose.project=$project" --format '{{.Names}}'
            docker ps --format '{{.Names}}' | grep '^pallet-camera-qc' || true; })
if [ -n "$running" ]; then
  echo "Another stack is running; stop it first:" >&2
  echo "$running" >&2
  exit 1
fi

# The precomputed motions as handed over: their catalogue and wait table must match bundle.env.
set -a; source "$handoff/bundle.env"; set +a
check() {
  local file=$1 expected=$2
  if [ "$(sha256sum < "$handoff/bundle/$file" | cut -d' ' -f1)" != "$expected" ]; then
    echo "$handoff/bundle/$file does not match bundle.env." >&2
    exit 1
  fi
}
check catalogue.json "$PREPARED_CATALOGUE_SHA256"
check wait-clearance.json "$PREPARED_WAIT_SHA256"

image=$("${compose[@]}" config --images | head -n 1)
image_id=$(docker image inspect --format '{{.Id}}' "$image" | cut -d: -f2 | cut -c1-12)
mkdir -p "$release/../commissioned"
commissioned=$(cd "$release/../commissioned" && pwd -P)/$image_id-${PREPARED_ARTIFACT_SHA256:0:12}
if [ ! -d "$commissioned" ]; then
  echo "Commissioning the precomputed motions in $image ..."
  # In a folder of its own, renamed when complete: a failed commissioning leaves nothing that would be reused.
  work=$(mktemp -d "$commissioned.XXXX")
  # The handoff's capsule and commissioning were made elsewhere: this image makes its own.
  find "$handoff/bundle" -maxdepth 1 -type f ! -name runtime-capsule.pickle ! -name runtime-commission.json \
    -exec cp {} "$work/" \;
  cp "$handoff/input-stacks.json" "$work/"
  chmod 755 "$work"
  docker run --rm --network none \
    -e PREPARED_CATALOGUE_SHA256 -e PREPARED_ARTIFACT_SHA256 -e PREPARED_WAIT_SHA256 \
    -v "$work:/bundle" "$image" python3 -B -c '
import os
from pathlib import Path
import polymx_planner
from polymx_planner.runtime_capsule import commission_runtime_capsule
b = Path("/bundle")
r = commission_runtime_capsule(b / "catalogue.json", b / "wait-clearance.json", b / "runtime-capsule.pickle",
    b / "runtime-commission.json", source_root=Path(polymx_planner.__file__).resolve().parent.parent,
    expected_catalogue_file_sha256=os.environ["PREPARED_CATALOGUE_SHA256"],
    expected_artifact_sha256=os.environ["PREPARED_ARTIFACT_SHA256"],
    expected_wait_sha256=os.environ["PREPARED_WAIT_SHA256"])
capsule, commissioning = r["capsule_sha256"], r["commissioning_sha256"]
(b / "hashes.env").write_text(f"PREPARED_CAPSULE_SHA256={capsule}\nPREPARED_COMMISSIONING_SHA256={commissioning}\n")'
  mv "$work" "$commissioned"
fi
source "$commissioned/hashes.env"
echo "Precomputed motions $PREPARED_ARTIFACT_SHA256, commissioned in $commissioned"

# The release's own launch line, from its Compose file.
mapfile -t command < <("${compose[@]}" config --format json | python3 -c '
import json, sys
print("\n".join(json.load(sys.stdin)["services"]["app"]["command"]))')

exec "${compose[@]}" run --rm -v "$commissioned:/precomputed-motions:ro" app "${command[@]}" \
  prepared_bundle_path:=/precomputed-motions \
  prepared_catalogue_sha256:="$PREPARED_CATALOGUE_SHA256" \
  prepared_artifact_sha256:="$PREPARED_ARTIFACT_SHA256" \
  prepared_wait_sha256:="$PREPARED_WAIT_SHA256" \
  prepared_runtime_capsule_sha256:="$PREPARED_CAPSULE_SHA256" \
  prepared_runtime_commissioning_sha256:="$PREPARED_COMMISSIONING_SHA256" \
  input_stacks_file:=/precomputed-motions/input-stacks.json \
  prepared_movj_speed_percent:=10 prepared_movl_speed_mm_s:=150 prepared_contact_speed_mm_s:=4 \
  motion_speed_limit_vj_pct:=10 motion_speed_limit_mms:=150 \
  "$@"

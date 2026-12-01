#!/bin/bash
# Runs the viewer on a virtual display and saves a picture of that display.
#
#   scripts/screenshot.sh [out.png] [arguments for farscreen...]
#
# Needs Xvfb, xdotool, ImageMagick and a software Vulkan driver (lavapipe);
# the cloud environment's setup script installs what the base image lacks.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-farscreen.png}
shift || true

cargo build --quiet -p farscreen
xvfb-run --auto-servernum --server-args="-screen 0 1600x1000x24" bash -c '
  out=$1; shift
  target/debug/farscreen "$@" & app=$!
  trap "kill $app 2>/dev/null || true" EXIT
  # Wait for the window, then for its first frame.
  timeout 30 xdotool search --sync --onlyvisible --name "^Farscreen" >/dev/null
  xdotool sleep 1
  import -window root "$out"
' -- "$out" "$@"
echo "$out"

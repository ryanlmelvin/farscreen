#!/bin/bash
# Farscreen — Copyright (C) 2026 Ryan L. Melvin
# SPDX-License-Identifier: GPL-3.0-only
# Runs the viewer on a virtual display and saves a picture of that display.
#
#   scripts/screenshot.sh [out.png] [arguments for farscreen...]
#
# With no arguments for farscreen it shows the test pattern. To see a session,
# name a server: scripts/screenshot.sh out.png 127.0.0.1:5901
#
# Needs Xvfb, xdotool, ImageMagick and a software Vulkan driver (lavapipe);
# the cloud environment's setup script installs what the base image lacks.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-farscreen.png}
shift || true
[ $# -gt 0 ] || set -- --test-pattern

cargo build --quiet -p farscreen
xvfb-run --auto-servernum --server-args="-screen 0 1600x1000x24" bash -c '
  out=$1; shift
  target/debug/farscreen "$@" & app=$!
  trap "kill $app 2>/dev/null || true" EXIT
  # Wait for the window, then for its first frame: until the viewer draws, the
  # display is one flat colour. A cold start can take several seconds to draw.
  timeout 30 xdotool search --sync --onlyvisible --class "^farscreen$" >/dev/null
  SECONDS=0
  while [ $SECONDS -lt 30 ]; do
    import -window root "$out"
    [ "$(identify -format %k "$out")" -gt 1 ] && exit 0
    xdotool sleep 0.5
  done
  echo "screenshot.sh: the viewer drew nothing in 30 seconds" >&2
  exit 1
' -- "$out" "$@"
echo "$out"

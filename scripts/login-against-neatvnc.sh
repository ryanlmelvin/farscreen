#!/bin/bash
# Farscreen — Copyright (C) 2026 Ryan L. Melvin
# SPDX-License-Identifier: GPL-3.0-only
# Logs in to a neatvnc server with security type 30, the Mac's account login:
# a wrong password and a wrong name must be turned away, and the right ones must
# get in, several times over, each with fresh random numbers.
#
# neatvnc wrote its side of this login so that Apple's own Screen Sharing client
# could get in, and shares no code with Farscreen. It is the nearest thing to a
# Mac that runs here. Run this after any change to the login.
#
# Needs wayvnc and sway, which the cloud environment does not install:
#   apt-get install -y --no-install-recommends wayvnc sway
set -euo pipefail
cd "$(dirname "$0")/.."

for tool in wayvnc sway openssl xvfb-run; do
  command -v "$tool" >/dev/null || {
    echo "needs $tool: apt-get install -y --no-install-recommends wayvnc sway" >&2
    exit 2
  }
done
cargo build --quiet -p farscreen

port=5977
password='correct horse battery staple'
dir=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$dir"' EXIT
mkdir -m 700 "$dir/run"
openssl genrsa -traditional -out "$dir/key" 2048 2>/dev/null
cat > "$dir/wayvnc.conf" <<CONF
address=127.0.0.1
port=$port
enable_auth=true
username=ryan
password=$password
rsa_private_key_file=$dir/key
relax_encryption=true
CONF
# A screen of one colour, so a look at one pixel shows the session is real.
printf 'output HEADLESS-1 resolution 800x600\noutput HEADLESS-1 bg #336699 solid_color\n' > "$dir/sway.conf"

XDG_RUNTIME_DIR="$dir/run" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
  sway --unsupported-gpu -c "$dir/sway.conf" > "$dir/sway.log" 2>&1 &
for _ in $(seq 100); do ls "$dir"/run/wayland-? >/dev/null 2>&1 && break; sleep 0.1; done
socket=$(basename "$(ls "$dir"/run/wayland-? | head -1)")
XDG_RUNTIME_DIR="$dir/run" WAYLAND_DISPLAY="$socket" \
  wayvnc -C "$dir/wayvnc.conf" -L info > "$dir/wayvnc.log" 2>&1 &
for _ in $(seq 100); do (exec 3<>/dev/tcp/127.0.0.1/$port) 2>/dev/null && break; sleep 0.1; done

target/debug/farscreen probe 127.0.0.1:$port | grep -q 'security type 30' || {
  echo "FAILED: the server does not offer security type 30" >&2
  exit 1
}

turned_away() {
  # xvfb-run sends the program's errors to standard output.
  if FARSCREEN_PASSWORD=$2 xvfb-run -a target/debug/farscreen "$1@127.0.0.1:$port" > "$dir/err" 2>&1; then
    echo "FAILED: $3 got in" >&2; exit 1
  fi
  grep -q 'rejected the login' "$dir/err" || { echo "FAILED: $3: $(cat "$dir/err")" >&2; exit 1; }
  echo "$3: turned away"
}
turned_away ryan 'wrong horse' "a wrong password"
turned_away bob "$password" "a wrong name"

# neatvnc 0.7.1 gets its own challenge wrong about once in 256 logins: when its
# public key begins with a zero byte it announces a key one byte shorter than
# the modulus it then sends, and no client can read that. Such a login stalls;
# it says nothing about Farscreen and is tried again.
logins=30
stalls=0
for n in $(seq $logins); do
  until FARSCREEN_PASSWORD=$password target/debug/farscreen check "ryan@127.0.0.1:$port" > "$dir/out" 2>&1; do
    grep -q 'stopped answering' "$dir/out" && [ $stalls -lt 3 ] || {
      echo "FAILED: login $n with the right password: $(cat "$dir/out")" >&2; exit 1
    }
    stalls=$((stalls + 1))
  done
  grep -q 'received the whole screen' "$dir/out" || { echo "FAILED: login $n: $(cat "$dir/out")" >&2; exit 1; }
done
echo "the right name and password: in, $logins times of $logins ($stalls stalled on the server's fault and tried again)"
[ "$(grep -c 'User "ryan" authenticated' "$dir/wayvnc.log")" = "$logins" ] || {
  echo "FAILED: the server did not count $logins logins" >&2; exit 1
}

# And once with the window: the screen it shows is the server's.
FARSCREEN_PASSWORD=$password scripts/screenshot.sh "$dir/in.png" "ryan@127.0.0.1:$port" > "$dir/out" 2>&1 || {
  echo "FAILED: the viewer: $(cat "$dir/out")" >&2; exit 1
}
colour=$(convert "$dir/in.png" -crop 1x1+400+300 -format '%[hex:u]' info:)
[ "$colour" = 336699 ] || { echo "FAILED: the viewer showed $colour, not the screen" >&2; exit 1; }
echo "the viewer shows the server's screen"
echo "passed"

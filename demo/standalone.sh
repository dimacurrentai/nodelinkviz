#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

./demo/build.sh
python3 demo/pack_standalone.py

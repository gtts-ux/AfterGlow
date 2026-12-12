#!/bin/sh
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
rustc --edition 2021 art.rs -o "$tmp/art"
cp starfall.asm "$tmp/"
dest=$PWD
cd "$tmp"
./art
rgbasm -o game.o starfall.asm
rgblink -o Starfall.gb game.o
# Recompute the header and global checksums. No proprietary boot or logo bytes.
rgbfix -f hg -p 0 -t STARFALL Starfall.gb
cp Starfall.gb "$dest/"

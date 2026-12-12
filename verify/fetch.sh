#!/bin/sh
# Fetch test inputs separately from the distributable. Run from the workspace
# root. Git content and standalone binary assets are pinned independently.
set -eu
export LC_ALL=C
output=${1:-target/roms}
mkdir -p "$output"
cd "$output"

checkout_revision() {
    directory=$1
    url=$2
    revision=$3
    if [ ! -e "$directory" ]; then
        git init -q "$directory"
    fi
    if [ ! -d "$directory/.git" ]; then
        echo "Expected a git checkout at $directory. Choose a new output directory." >&2
        exit 1
    fi
    if ! git -C "$directory" rev-parse --verify HEAD >/dev/null 2>&1; then
        git -C "$directory" -c core.autocrlf=false fetch -q --depth=1 "$url" "$revision"
        git -C "$directory" -c core.autocrlf=false checkout -q --detach FETCH_HEAD
    fi
    if [ "$(git -C "$directory" rev-parse HEAD)" != "$revision" ] ||
       ! git -C "$directory" diff --quiet HEAD --; then
        echo "Checkout at $directory differs from $revision. Choose a new output directory." >&2
        exit 1
    fi
}

check_digest() {
    if command -v sha256sum >/dev/null 2>&1; then
        digest=$(sha256sum "$1" | awk '{print $1}')
    else
        digest=$(shasum -a 256 "$1" | awk '{print $1}')
    fi
    if [ "$digest" != "$2" ]; then
        echo "SHA-256 mismatch for $1" >&2
        exit 1
    fi
}

download_checked() {
    if [ ! -e "$1" ]; then
        curl -fLsS --retry 3 "$2" -o "$1.part"
        check_digest "$1.part" "$3"
        mv "$1.part" "$1"
    else
        check_digest "$1" "$3"
    fi
}

checkout_revision gb-test-roms https://github.com/retrio/gb-test-roms.git c240dd7d700e5c0b00a7bbba52b53e4ee67b5f15
checkout_revision dmg-acid2 https://github.com/mattcurrie/dmg-acid2.git 8a98ce731f96dde032ffb22ec36dc985d78fdb18
checkout_revision SameSuite https://github.com/LIJI32/SameSuite.git f15645fb049a47ea235f6d2c9a033e72d8087901
checkout_revision mooneye-test-suite https://github.com/Gekkio/mooneye-test-suite.git 31510e12eea6286d36eea060a6adde755e1067aa

moon=mts-20260714-0944-31510e1
download_checked moon.tar.gz "https://gekkio.fi/files/mooneye-test-suite/$moon/$moon.tar.gz" 5f0694e4e9e58441db23ff057a5ab681870d4cfaed91267e99885936db8e6f1d
tar -xzf moon.tar.gz
download_checked dmg-acid2/dmg-acid2.gb https://github.com/mattcurrie/dmg-acid2/releases/download/v1.0/dmg-acid2.gb 464e14b7d42e7feea0b7ede42be7071dc88913f75b9ffa444299424b63d1dff1
check_digest dmg-acid2/img/reference-dmg.png ca966d50895c7efef05838590d148c2cbfd7fba57dab986f25b35b4da71abb57

# Build only RGBDS tools used by the SameSuite Makefile, in this directory.
# A local v0.8.0 installation avoids the C++ and Bison prerequisites.
if ! rgbasm -V 2>/dev/null | grep -q '^rgbasm v0\.8\.0$'; then
    checkout_revision rgbds https://github.com/gbdev/rgbds.git 556c8a968aebfa5ed20589b514690a5e26e7c0d0
    if command -v brew >/dev/null 2>&1 && brew --prefix bison >/dev/null 2>&1; then
        export PATH="$(brew --prefix bison)/bin:$PATH"
    fi
    make -C rgbds -j2 CXXFLAGS='-O2 -DNDEBUG' rgbasm rgblink rgbfix
    export PATH="$PWD/rgbds:$PATH"
fi
make -C SameSuite -j2
check_digest SameSuite/apu/div_write_trigger.gb 6c6dbc3ec9719ee2bc2d3ac69e6a520dcc149be77f5f209d46cfacec464f2378
check_digest SameSuite/apu/div_write_trigger_10.gb abe63dd5c25390fb28e56f44bb3fd89bcc72657f9b26137863e0bd9e6ee609a4
check_digest SameSuite/interrupt/ei_delay_halt.gb 5b805e3fc3ea31f986c882d9399013255382e43d5b5bbcc9379d5b2c632899dc
echo "ROM inputs ready in $PWD"

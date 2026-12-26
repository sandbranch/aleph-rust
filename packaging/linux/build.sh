#!/bin/bash
# build.sh: builds target/linux/release/aleph-rust. Runs inside in.sh's system.
set -euo pipefail
# The C++ library goes into the program: the one it needs is newer than Debian 12's.
export ORT_CXX_STDLIB=static=stdc++
cpp=$(gcc -print-file-name=libstdc++.a)
RUSTFLAGS="-L native=$(dirname "$cpp") -C link-arg=/opt/isoc23.o"
export RUSTFLAGS
cargo build --locked --release -p aleph-desktop --target-dir target/linux
program=target/linux/release/aleph-rust
newest=$(objdump -T $program | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
echo "It needs $newest"
if [ "$(printf '%s\n' GLIBC_2.35 "$newest" | sort -V | tail -1)" != GLIBC_2.35 ]; then echo "That is newer than Ubuntu 22.04's"; exit 1; fi
if readelf -d $program | grep stdc++; then echo "The C++ library isn't in it"; exit 1; fi

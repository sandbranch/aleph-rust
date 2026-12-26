#!/bin/bash
# in.sh COMMAND...: runs a command in the system the Linux program is built on (Dockerfile). Needs Docker.
#   packaging/linux/in.sh packaging/linux/build.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
docker build -q -t aleph-rust-linux packaging/linux > /dev/null
mkdir -p target/linux/home
exec docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:/src" -w /src \
  -e HOME=/src/target/linux/home -e CARGO_HOME=/src/target/linux/home/cargo -e CARGO_TERM_COLOR aleph-rust-linux "$@"

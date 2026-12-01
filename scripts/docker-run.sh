#!/usr/bin/env bash
# Run a command inside the reproducible build container with caches.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
docker volume create nutshell-cargo >/dev/null
docker volume create nutshell-target >/dev/null
exec docker run --rm ${DOCKER_FLAGS:-} \
  -v "$ROOT":/src \
  -v nutshell-cargo:/home/builder/.cargo/registry \
  -v nutshell-target:/src/src-tauri/target \
  -w /src nutshell-build bash -lc "$*"

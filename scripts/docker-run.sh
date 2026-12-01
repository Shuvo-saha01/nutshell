#!/usr/bin/env bash
# Run a command inside the reproducible build container (image: nutshell-build,
# see docker/build.Dockerfile) with persistent cargo registry and target caches.
#
#   scripts/docker-run.sh cargo build --release -p nutshell
#
# The repository is mounted at /src. Build output goes to the named volume
# nutshell-build-target (CARGO_TARGET_DIR=/home/builder/target in the image),
# never to ./target, so host and container builds don't clobber each other.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IMAGE="${NUTSHELL_BUILD_IMAGE:-nutshell-build}"
if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
  echo "docker image '$IMAGE' not found; build it with:" >&2
  echo "  docker build --build-arg UBUNTU_MIRROR=http://mirrors.edge.kernel.org/ubuntu -t $IMAGE -f docker/build.Dockerfile docker" >&2
  exit 1
fi
docker volume create nutshell-cargo >/dev/null
docker volume create nutshell-build-target >/dev/null
TTY_FLAGS=()
[ -t 0 ] && [ -t 1 ] && TTY_FLAGS=(-it)
exec docker run --rm "${TTY_FLAGS[@]}" ${DOCKER_FLAGS:-} \
  -v "$ROOT":/src \
  -v nutshell-cargo:/home/builder/.cargo/registry \
  -v nutshell-build-target:/home/builder/target \
  -w /src "$IMAGE" bash -lc "$*"

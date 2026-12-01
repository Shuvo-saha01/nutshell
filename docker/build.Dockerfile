# Reproducible build environment for Nutshell (Rust + Slint) .deb packages.
# Built on Ubuntu 22.04 so the resulting binary only needs glibc 2.35 and
# runs on Ubuntu 22.04+, Debian 12+ and derivatives.
#
#   docker build --build-arg UBUNTU_MIRROR=http://mirrors.edge.kernel.org/ubuntu \
#       -t nutshell-build -f docker/build.Dockerfile docker
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
# Override with --build-arg UBUNTU_MIRROR=... if the default mirror is unreachable.
ARG UBUNTU_MIRROR=http://archive.ubuntu.com/ubuntu
RUN sed -i "s#http://archive.ubuntu.com/ubuntu#${UBUNTU_MIRROR}#g; s#http://security.ubuntu.com/ubuntu#${UBUNTU_MIRROR}#g" /etc/apt/sources.list
# - build-essential/pkg-config/cmake: C deps built from source (bundled SQLite, libwebp, ...)
# - fontconfig/freetype: Slint text rendering
# - xkbcommon/wayland/X11 libs: winit windowing on Wayland and X11
# - EGL/GL headers: Slint's femtovg (OpenGL) renderer
# - glib/gio: D-Bus, GSettings (GNOME keybinding), portal access
# - dpkg-dev (dpkg-shlibdeps), fakeroot, lintian, file: packaging
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential pkg-config cmake curl ca-certificates git file xz-utils \
      dpkg-dev fakeroot lintian desktop-file-utils appstream \
      libfontconfig1-dev libfreetype-dev \
      libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
      libx11-dev libx11-xcb-dev libxcursor-dev libxrandr-dev libxi-dev libxcb1-dev \
      libegl-dev libgl-dev \
      libglib2.0-dev libdbus-1-dev \
    && rm -rf /var/lib/apt/lists/*
ARG USER_ID=1000
RUN useradd -m -u ${USER_ID} builder \
    && mkdir -p /home/builder/target /home/builder/.cargo/registry \
    && chown -R builder:builder /home/builder
USER builder
# The workspace is bind-mounted at /src; build output goes to a named volume
# (see scripts/docker-run.sh) so it never mixes with host builds in ./target.
ENV PATH=/home/builder/.cargo/bin:$PATH CARGO_HOME=/home/builder/.cargo \
    CARGO_TARGET_DIR=/home/builder/target NUTSHELL_BUILD_CONTAINER=1
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
WORKDIR /src

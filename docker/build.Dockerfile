# Reproducible build environment for Nutshell .deb packages.
# Built on Ubuntu 22.04 so the resulting binary runs on 22.04+, Debian 12+ and derivatives.
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
# Override with --build-arg UBUNTU_MIRROR=... if the default mirror is unreachable.
ARG UBUNTU_MIRROR=http://archive.ubuntu.com/ubuntu
RUN sed -i "s#http://archive.ubuntu.com/ubuntu#${UBUNTU_MIRROR}#g; s#http://security.ubuntu.com/ubuntu#${UBUNTU_MIRROR}#g" /etc/apt/sources.list
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential curl ca-certificates git pkg-config file xz-utils \
      libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev \
      librsvg2-dev libayatana-appindicator3-dev libssl-dev patchelf \
    && rm -rf /var/lib/apt/lists/*
ARG NODE_VERSION=24.11.1
RUN curl -fsSL https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz \
      | tar -xJ -C /usr/local --strip-components=1 \
    && npm install -g pnpm@10
ARG USER_ID=1000
RUN useradd -m -u ${USER_ID} builder
USER builder
ENV PATH=/home/builder/.cargo/bin:$PATH CARGO_HOME=/home/builder/.cargo
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
WORKDIR /src

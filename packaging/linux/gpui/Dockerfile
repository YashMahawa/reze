# The oldest base Reze's Linux build supports: Ubuntu 20.04 (glibc 2.31), so
# one binary runs on Ubuntu 22.04, Debian 12, RHEL 9 and everything newer.
# Builds x86_64 on an x86_64 host (CI) or cross-compiles from arm64 (colima
# on an Apple silicon Mac, where only test binaries run under Rosetta).
#   docker build -t reze-gpui-builder:u20 packaging/linux/gpui
FROM ubuntu:20.04
ENV DEBIAN_FRONTEND=noninteractive
RUN if [ "$(dpkg --print-architecture)" != amd64 ]; then \
      dpkg --add-architecture amd64 \
      && sed -i 's/^deb http/deb [arch=arm64] http/' /etc/apt/sources.list \
      && for suite in focal focal-updates focal-security; do \
           echo "deb [arch=amd64] http://archive.ubuntu.com/ubuntu $suite main universe"; \
         done > /etc/apt/sources.list.d/amd64.list; \
    fi \
 && apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends \
      build-essential gcc-x86-64-linux-gnu g++-x86-64-linux-gnu pkg-config ca-certificates curl git file \
      python3 librsvg2-bin dpkg-dev openssl \
      libc6:amd64 libstdc++6:amd64 \
      libxkbcommon-dev:amd64 libxkbcommon-x11-dev:amd64 libwayland-dev:amd64 libvulkan-dev:amd64 \
      libxcb1-dev:amd64 libx11-xcb-dev:amd64 libxcb-xkb-dev:amd64 libfontconfig1-dev:amd64 libfreetype6-dev:amd64 \
      libasound2-dev:amd64 libenchant-2-2:amd64 \
 && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/root/.cargo
RUN curl --proto =https --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.1 --target x86_64-unknown-linux-gnu
ENV PATH=/root/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc \
    CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc \
    CXX_x86_64_unknown_linux_gnu=x86_64-linux-gnu-g++ \
    AR_x86_64_unknown_linux_gnu=x86_64-linux-gnu-ar \
    PKG_CONFIG_ALLOW_CROSS=1 \
    PKG_CONFIG_LIBDIR=/usr/lib/x86_64-linux-gnu/pkgconfig:/usr/share/pkgconfig

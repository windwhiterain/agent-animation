# Builder image for the animation daemon. It is NOT used at benchmark run time;
# the runtime image has no compiler. Build the daemon binary on the host with
# scripts/build_daemon.py, which mounts the repository and Cargo cache from the
# host and writes target/release/agent-animation-daemon.
#
#   docker build -f benchmark/images/Dockerfile.builder -t animation-benchmark-builder:2026-12-22 benchmark/images
FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive \
    CARGO_HOME=/opt/cargo \
    RUSTUP_HOME=/opt/rustup \
    RUSTUP_DIST_SERVER=https://rsproxy.cn \
    RUSTUP_UPDATE_ROOT=https://rsproxy.cn/rustup \
    PATH=/opt/cargo/bin:$PATH

RUN sed -i 's|http://archive.ubuntu.com/ubuntu|http://mirrors.ustc.edu.cn/ubuntu|g; s|http://security.ubuntu.com/ubuntu|http://mirrors.ustc.edu.cn/ubuntu|g' /etc/apt/sources.list.d/ubuntu.sources && \
    apt-get update && apt-get install -y --no-install-recommends \
      build-essential cmake clang pkg-config git curl ca-certificates \
      libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
      libxrandr-dev libxi-dev && \
    rm -rf /var/lib/apt/lists/*

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
      sh -s -- -y --default-toolchain 1.96.0 --profile minimal && \
    chmod -R a+rX /opt/cargo /opt/rustup

RUN printf '%s\n' \
      '[source.crates-io]' 'replace-with = "rsproxy-sparse"' \
      '[source.rsproxy-sparse]' 'registry = "sparse+https://rsproxy.cn/index/"' \
      > /opt/cargo/config.toml

WORKDIR /workspace/agent-animation

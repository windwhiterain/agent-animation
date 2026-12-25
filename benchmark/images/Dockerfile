# Build from the directory that contains agent-animation, agent-editor,
# agent-renderer and Rusd:
#   docker build -f agent-animation/benchmark/images/Dockerfile \
#     -t animation-benchmark:2026-12-22 .
FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive \
    CARGO_HOME=/opt/cargo \
    RUSTUP_HOME=/opt/rustup \
    CARGO_TARGET_DIR=/opt/target \
    RUSTUP_DIST_SERVER=https://rsproxy.cn \
    RUSTUP_UPDATE_ROOT=https://rsproxy.cn/rustup \
    PATH=/opt/cargo/bin:$PATH

RUN sed -i 's|http://archive.ubuntu.com/ubuntu|http://mirrors.ustc.edu.cn/ubuntu|g; s|http://security.ubuntu.com/ubuntu|http://mirrors.ustc.edu.cn/ubuntu|g' /etc/apt/sources.list.d/ubuntu.sources && \
    apt-get update && apt-get install -y --no-install-recommends \
      build-essential cmake clang pkg-config git curl ca-certificates \
      ffmpeg python3 python3-dev \
      libvulkan1 vulkan-tools mesa-vulkan-drivers \
      libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
      libxrandr-dev libxi-dev && \
    rm -rf /var/lib/apt/lists/*

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | \
      sh -s -- -y --default-toolchain 1.96.0 --profile minimal && \
    chmod -R a+rX /opt/cargo /opt/rustup

RUN mkdir -p /opt/cargo && printf '%s\n' \
      '[source.crates-io]' 'replace-with = "rsproxy-sparse"' \
      '[source.rsproxy-sparse]' 'registry = "sparse+https://rsproxy.cn/index/"' \
      > /opt/cargo/config.toml

WORKDIR /workspace/agent-animation
COPY agent-animation/ ./
COPY agent-editor/ /workspace/agent-editor/
COPY agent-renderer/ /workspace/agent-renderer/
COPY Rusd/ /workspace/Rusd/

# Compile the fixed toolchain once. Runs mount the workspace read-only and use
# their own writable output directory; they never compile model-dependent code
# into this shared image.
RUN cargo build --release --locked -p agent-animation-tool && \
    cargo build --release --locked -p agent-animation-host --examples && \
    chmod -R a+rX /opt/cargo /opt/rustup /opt/target && \
    rm -rf /opt/target/debug

ENV NVIDIA_DRIVER_CAPABILITIES=graphics,utility
COPY agent-animation/benchmark/images/benchmark-run.sh /usr/local/bin/benchmark-run
COPY agent-animation/benchmark/images/nvidia_icd.json /usr/share/vulkan/icd.d/nvidia_icd.json
RUN chmod 0755 /usr/local/bin/benchmark-run
CMD ["/bin/bash"]

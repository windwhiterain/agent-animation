# Runtime image for the animation benchmark.
#
# The image carries only the immutable runtime: Python, ffmpeg and the Vulkan /
# window-system libraries the daemon and renderer use. It does NOT carry the
# repository, assets, Cargo, Rust, the daemon binary or any other shared file:
# those are bind-mounted read-only when a container starts, so there is one
# copy on the host and changing the source never rebuilds this image.
#
# Build from this directory (small context; no repository copy):
#   docker build -f benchmark/images/Dockerfile -t animation-benchmark:2026-12-22 benchmark/images
FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

RUN sed -i 's|http://archive.ubuntu.com/ubuntu|http://mirrors.ustc.edu.cn/ubuntu|g; s|http://security.ubuntu.com/ubuntu|http://mirrors.ustc.edu.cn/ubuntu|g' /etc/apt/sources.list.d/ubuntu.sources && \
    apt-get update && apt-get install -y --no-install-recommends \
      python3 python3-pil \
      ffmpeg \
      libvulkan1 vulkan-tools mesa-vulkan-drivers \
      libegl1 libgl1 \
      libxkbcommon0 libwayland-client0 \
      libx11-6 libxcursor1 libxrandr2 libxi6 \
      ca-certificates && \
    rm -rf /var/lib/apt/lists/*

ENV NVIDIA_DRIVER_CAPABILITIES=graphics,utility

COPY benchmark-run.sh /usr/local/bin/benchmark-run
COPY nvidia_icd.json /usr/share/vulkan/icd.d/nvidia_icd.json
RUN chmod 0755 /usr/local/bin/benchmark-run

CMD ["/bin/bash"]

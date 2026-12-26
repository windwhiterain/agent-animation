#!/bin/sh
set -eu
# Runtime containers receive the repository and the daemon binary as read-only
# mounts; only their staging directory is writable. Give the process a private
# HOME under /run.
mkdir -p /run/home
export HOME=/run/home
exec "$@"

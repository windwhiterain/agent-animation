#!/bin/sh
set -eu
# Seed this run's private Cargo state from the fixed image. Writes never touch
# the shared image cache or another run.
mkdir -p /run/target /run/cargo /run/home
cp -a --reflink=auto /opt/target/. /run/target/
cp -a --reflink=auto /opt/cargo/. /run/cargo/
export CARGO_HOME=/run/cargo HOME=/run/home
exec "$@"

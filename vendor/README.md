# Vendored crates

Small third-party crates copied here so the offline release build
(`CARGO_NET_OFFLINE=true`, `--locked`) can decode JPEG base-colour textures
without adding a registry dependency to the prewarmed benchmark image.

- `zune-core` 0.5.5 — core colours/types used by `zune-jpeg`
  (MIT OR Apache-2.0 OR Zlib; licences beside it).
- `zune-jpeg` 0.5.17 — pure-Rust JPEG decoder (MIT OR Apache-2.0 OR Zlib;
  licences beside it). `Cargo.toml` points its `zune-core` dependency at the
  sibling copy.

They are used only by `crates/agent-animation-render/src/texture.rs`. PNG
decoding uses the `png` crate already present in the workspace lockfile.

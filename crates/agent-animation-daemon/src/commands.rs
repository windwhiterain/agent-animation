//! Command catalog and module exports. The daemon publishes these names; the
//! Python client turns the greeting into methods.

pub use crate::camera::{camera_add, camera_info};
pub use crate::describe::describe;
pub use crate::frame::frame;
pub use crate::jumps::jumps;
pub use crate::layers::layers;
pub use crate::measure::measure;
pub use crate::paths::paths;
pub use crate::run::run_graph;
pub use crate::units::units;

pub const CATALOG: &[(&str, &str)] = &[
    ("hello", "Published commands and protocol version."),
    ("describe", "Describe a rig: joints, clips, channels, aliases."),
    ("frame", "Evaluate one frame: every joint's local and world pose, every blend shape weight."),
    ("measure", "Measure distances, heights, angles or blend shape weights over a clip."),
    ("jumps", "Find abrupt changes of speed (corners) in a clip."),
    ("layers", "What each graph layer wrote, moved, turned and missed."),
    ("paths", "Trace joints or controllers over time, optionally drawing a plot."),
    ("run_graph", "Compose a graph and optionally bake it into a copy of its asset."),
    ("units", "Report or convert an asset's stage units."),
    ("camera_add", "Seed a camera bone into a copy of an asset."),
    ("camera_info", "Report the camera bone an asset carries."),
    ("render_still", "Render one frame of an asset to a PNG."),
    ("render_clip", "Render an asset's clip to an H.264 mp4."),
    ("shutdown", "Stop the daemon."),
];

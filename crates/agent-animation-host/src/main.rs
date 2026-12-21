//! Direct winit viewport for one character asset.
//!
//! ```text
//! agent-animation-host [asset.usdc] [--axes rules.json] [--trace-axes] [--smoke]
//! ```
//!
//! Without `--axes` the axis rule table is the one beside the asset
//! (`name.axes.json`), and without that every joint follows the bone it drives.

use std::error::Error;
use std::path::PathBuf;

use agent_animation::MainAxes;
use agent_animation_host::{AnimationApp, run_viewport};
use agent_renderer::WgpuRenderer;

fn main() -> Result<(), Box<dyn Error>> {
    let mut asset = None;
    let mut axes: Option<PathBuf> = None;
    let mut smoke = false;
    let mut trace_axes = false;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--smoke" => smoke = true,
            "--trace-axes" => trace_axes = true,
            "--axes" => {
                axes = Some(arguments.next().ok_or("--axes wants a path")?.into());
            }
            "--help" | "-h" => {
                println!(
                    "usage: agent-animation-host [asset.usdc] [--axes rules.json] [--trace-axes] [--smoke]"
                );
                return Ok(());
            }
            other => asset = Some(other.to_owned()),
        }
    }
    let path = asset.unwrap_or_else(|| "examples/HumanFemale.walk.usdc".to_owned());

    let renderer = pollster::block_on(WgpuRenderer::new())?;
    let mut app = AnimationApp::new(&path, smoke)?;
    if let Some(path) = axes {
        let table = MainAxes::load(&path).map_err(std::io::Error::other)?;
        app = app.with_axes(table);
        println!("axis rules: {} (from --axes)", path.display());
    }
    println!("{}", app.axis_summary());
    if trace_axes {
        for line in app.axis_table() {
            println!("  {line}");
        }
    }
    run_viewport(renderer, app, smoke)
}

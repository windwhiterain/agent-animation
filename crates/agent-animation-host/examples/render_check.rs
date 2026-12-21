//! Offscreen check: render the example character at two times into PNGs.
//!
//! ```text
//! cargo run -p agent-animation-host --example render_check
//! ```
//!
//! Writes `.dev/check_t0.png` and `.dev/check_t110.png`, framed the way
//! `.dev/diagnostics/verify.rs` framed its own checks.
//!
//! Both frames go through one `SkinRenderer`, one `Resources` and one
//! `WgpuRenderer`: the second frame changes nothing but the skeleton uniform
//! (`write_buffer`), so nothing is uploaded twice and no bind group is rebuilt.
//!
//! Each mesh is drawn in its authored `primvars:displayColor` — skin, hair,
//! shirt, skirt and shoes differ — so these images exercise the material path
//! too. `.dev/check_colored_t0.png` / `_t110.png` were made from exactly that
//! colour path, but they predate the camera-riding lighting (DESIGN §6.6), so
//! a pixel-for-pixel comparison against them no longer holds: what they pin
//! down is the base colour, not the shading.

use agent_animation::Character;
use agent_animation_render::SkinRenderer;
use agent_renderer::{Resources, WgpuRenderer};
use glam::{Mat4, Vec3};
use std::collections::BTreeSet;

const WIDTH: u32 = 960;
const HEIGHT: u32 = 720;
const FRAMES: [(f64, &str); 2] = [(0.0, ".dev/check_t0.png"), (110.0, ".dev/check_t110.png")];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "examples/HumanFemale.walk.usdc".to_string());
    let mut character = Character::open(&path)?;
    for diagnostic in character.diagnostics().iter().take(5) {
        eprintln!("diagnostic: {diagnostic}");
    }
    report_materials(&character);

    let mut skin = SkinRenderer::new();
    let mut resources = Resources::default();
    let mut renderer = pollster::block_on(WgpuRenderer::new())?;

    for (time, output) in FRAMES {
        character.set_time(time);
        let evaluation = character.evaluate();
        let world = &evaluation
            .skeletons
            .first()
            .ok_or("the character has no skeleton")?
            .world;
        let view_projection = camera(world, WIDTH, HEIGHT);
        let hand = character
            .scene()
            .skeletons
            .first()
            .and_then(|definition| definition.joint_index("LIndexMid"))
            .and_then(|joint| world.get(joint))
            .map(|matrix| matrix.w_axis.truncate().to_array());
        println!("t = {time}: hand at {hand:?}");

        if skin.size() != (WIDTH, HEIGHT) {
            let report = skin.sync(character.scene(), (WIDTH, HEIGHT), &mut resources)?;
            println!(
                "sync: {} meshes uploaded, {} skipped, {} skeletons",
                report.meshes_uploaded, report.meshes_skipped, report.skeletons
            );
            for diagnostic in &report.diagnostics {
                eprintln!("skin diagnostic: {diagnostic}");
            }
        }
        skin.update_pose(&evaluation, view_projection, &mut resources)?;

        let png = renderer.render_png(skin.graph(), &resources, WIDTH, HEIGHT)?;
        if let Some(directory) = std::path::Path::new(output).parent() {
            std::fs::create_dir_all(directory)?;
        }
        std::fs::write(output, png)?;
        let sync = renderer.last_buffer_sync();
        println!(
            "t = {time}: {} meshes, {} passes, buffers recreated {} / rewritten {}, wrote {output}",
            skin.mesh_count(),
            skin.graph().passes.len(),
            sync.recreated,
            sync.rewritten
        );
    }
    Ok(())
}

fn report_materials(character: &Character) {
    let mut authored = BTreeSet::new();
    let mut missing = 0;
    for mesh in &character.scene().meshes {
        match mesh.material.as_ref().and_then(|hint| hint.display_color) {
            Some(colour) => {
                authored.insert(colour.map(|channel| (channel * 1000.0) as u32));
            }
            None => missing += 1,
        }
    }
    println!(
        "materials: {} meshes in {} authored displayColors, {missing} on the placeholder",
        character.scene().meshes.len(),
        authored.len()
    );
}

fn camera(world: &[Mat4], width: u32, height: u32) -> Mat4 {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for matrix in world {
        let point = matrix.w_axis.truncate();
        min = min.min(point);
        max = max.max(point);
    }
    let center = (min + max) * 0.5;
    let radius = min.distance(max) * 0.5;
    let distance = (radius / (std::f32::consts::FRAC_PI_4 * 0.5).tan() * 1.2).max(2.0);
    let yaw: f32 = 0.65;
    let pitch: f32 = 0.25;
    let eye = center
        + Vec3::new(
            distance * yaw.sin() * pitch.cos(),
            distance * yaw.cos() * pitch.cos(),
            distance * pitch.sin(),
        );
    let view = Mat4::look_at_rh(eye, center, Vec3::Z);
    let projection = Mat4::perspective_rh(
        std::f32::consts::FRAC_PI_4,
        width as f32 / height as f32,
        0.05,
        (distance * 4.0 + 100.0).max(100.0),
    );
    projection * view
}

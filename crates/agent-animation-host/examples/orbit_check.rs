//! Lighting check: render one pose from eight yaw angles into `.dev/orbit_*.png`.
//!
//! ```text
//! cargo run -p agent-animation-host --example orbit_check
//! ```
//!
//! The key light rides the camera (DESIGN §6.6), so the eight frames are the
//! check on that: their character pixels should measure alike. A light pinned
//! to the world instead peaks on the side it points at and falls to the ambient
//! term on the far side, which is what "the dark side is flat" looks like as a
//! number. Compare the mean luminance over the character, and the spread of
//! luminance inside its darker half.
//!
//! All eight frames go through one `SkinRenderer` and one `Resources`: only the
//! skeleton uniform is rewritten, exactly as a live orbit does.

use agent_animation::Character;
use agent_animation_render::SkinRenderer;
use agent_renderer::{Resources, WgpuRenderer};
use glam::{Mat4, Vec3};

const WIDTH: u32 = 400;
const HEIGHT: u32 = 560;
const STEPS: usize = 8;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut character = Character::open("examples/HumanFemale.walk.usdc")?;
    character.set_time(0.0);
    let evaluation = character.evaluate();
    let world = &evaluation
        .skeletons
        .first()
        .ok_or("the character has no skeleton")?
        .world;

    let mut skin = SkinRenderer::new();
    let mut resources = Resources::default();
    let mut renderer = pollster::block_on(WgpuRenderer::new())?;
    let report = skin.sync(character.scene(), (WIDTH, HEIGHT), &mut resources)?;
    println!(
        "sync: {} meshes uploaded, {} skipped",
        report.meshes_uploaded, report.meshes_skipped
    );
    std::fs::create_dir_all(".dev")?;

    for step in 0..STEPS {
        let yaw = step as f32 * std::f32::consts::TAU / STEPS as f32;
        skin.update_pose(
            &evaluation,
            camera(world, yaw, WIDTH, HEIGHT),
            &mut resources,
        )?;
        let png = renderer.render_png(skin.graph(), &resources, WIDTH, HEIGHT)?;
        let output = format!(".dev/orbit_{step}.png");
        std::fs::write(&output, png)?;
        println!("yaw {:3.0} deg -> {output}", yaw.to_degrees());
    }
    Ok(())
}

/// The same framing the render check uses, turned `yaw` radians about the rig.
fn camera(world: &[Mat4], yaw: f32, width: u32, height: u32) -> Mat4 {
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

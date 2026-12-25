//! What an asset's face is, as the importer reads it: the clip's blend shape
//! channels, the weight each rests at, and the targets the meshes carry.
//!
//! `cargo run -p agent-usd --example blendshape_probe -- examples/HumanFemale.walk.usdc`

use agent_usd::{CharacterScene, Stage};

fn main() {
    let source = std::env::args().nth(1).expect("an asset path");
    let stage = Stage::open(&source).expect("open the stage");
    let scene = CharacterScene::import(&stage).expect("import the scene");
    for clip in &scene.clips {
        println!("clip {}: {} channels", clip.path, clip.channels.len());
        let resting = (0..clip.channels.len())
            .filter_map(|channel| {
                let weight = clip.rest_weight(channel);
                (weight != 0.0).then(|| (weight, clip.channels[channel].as_str()))
            })
            .collect::<Vec<_>>();
        println!("  {} carry a rest weight:", resting.len());
        for (weight, name) in &resting {
            println!("    {weight:+.4} {name}");
        }
    }
    let mut targets = 0usize;
    let mut offsets = 0usize;
    for mesh in &scene.meshes {
        if mesh.blend_shapes.is_empty() {
            continue;
        }
        let moved: usize = mesh
            .blend_shapes
            .iter()
            .map(|shape| shape.offsets.len())
            .sum();
        // How many channels move one point: what a shader would have to hold
        // per vertex if it summed the shapes itself.
        let mut moving = vec![0usize; mesh.positions.len()];
        for shape in &mesh.blend_shapes {
            for point in &shape.point_indices {
                moving[*point as usize] += 1;
            }
        }
        println!(
            "{}: {} points, {} blend shapes, {moved} offsets, at most {} channels on one point",
            mesh.path,
            mesh.positions.len(),
            mesh.blend_shapes.len(),
            moving.iter().copied().max().unwrap_or(0),
        );
        targets += mesh.blend_shapes.len();
        offsets += moved;
    }
    println!("{targets} blend shape targets, {offsets} offsets in all");
}

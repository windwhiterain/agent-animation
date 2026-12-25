//! `describe`: what a graph has to be written against.

use crate::arguments::Arguments;
use crate::asset::Asset;

pub fn describe(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let path = arguments.first().ok_or("describe wants an asset")?;
    let asset = Asset::open(path, arguments.value("--skeleton"))?;
    let description =
        agent_animation_graph::describe(&asset.stage, &asset.scene, &asset.axes, &asset.face);
    if arguments.flag("--json") {
        say!("{}", serde_json::to_string_pretty(&description)?);
        return Ok(());
    }
    say!("source: {}", description.source);
    say!(
        "rate: {} time codes per second; the stage's animation is {}..{}",
        description.time_codes_per_second, description.time_range.0, description.time_range.1
    );
    say!("meshes: {}", description.meshes);
    if !description.blend_shapes.is_empty() {
        let offsets: usize = description
            .blend_shapes
            .iter()
            .map(|mesh| mesh.offsets)
            .sum();
        say!(
            "blend shapes: {} meshes, {} targets, {offsets} offsets",
            description.blend_shapes.len(),
            description.blend_shape_targets,
        );
    }
    if !description.face_aliases.is_empty() {
        let names = description
            .face_aliases
            .iter()
            .map(|alias| alias.name.as_str())
            .collect::<Vec<_>>();
        say!(
            "face aliases: {} ({}) (describe --json says what each drives)",
            names.len(),
            names.join(", ")
        );
    }
    for skeleton in &description.skeletons {
        say!(
            "skeleton {} (clip {})",
            skeleton.path,
            skeleton.clip.as_deref().unwrap_or("none")
        );
        say!(
            "  {:<40} {:<40} {:>24} {:>8}  stick",
            "joint", "parent", "rest world", "bone"
        );
        for joint in &skeleton.joints {
            say!(
                "  {:<40} {:<40} {:>24} {:>8}  {}",
                joint.name,
                joint.parent.as_deref().unwrap_or("-"),
                point(joint.rest_world),
                joint
                    .bone_length
                    .map_or_else(|| "-".to_owned(), |length| format!("{length:.2}")),
                joint.stick.map_or_else(|| "-".to_owned(), direction),
            );
        }
    }
    for clip in &description.clips {
        let (first, last) = match (clip.key_times.first(), clip.key_times.last()) {
            (Some(first), Some(last)) => (first, last),
            _ => continue,
        };
        say!(
            "clip {}: {} joints, {} key times {first}..{last}, plays {:?}",
            clip.path,
            clip.joints,
            clip.key_times.len(),
            clip.playback_range
        );
        if !clip.channels.is_empty() {
            let resting = clip
                .channels
                .iter()
                .filter(|channel| channel.rest != 0.0)
                .count();
            say!(
                "  face: {} blend shape channels, {resting} carrying a rest weight \
                 (describe --json lists every channel and its weight)",
                clip.channels.len(),
            );
        }
    }
    for diagnostic in &description.diagnostics {
        say!("diagnostic: {diagnostic}");
    }
    Ok(())
}

fn point(point: [f32; 3]) -> String {
    format!("({:.2}, {:.2}, {:.2})", point[0], point[1], point[2])
}

fn direction(direction: [f32; 3]) -> String {
    format!(
        "({:.2}, {:.2}, {:.2})",
        direction[0], direction[1], direction[2]
    )
}

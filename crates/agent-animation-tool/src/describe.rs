//! `describe`: what a graph has to be written against.

use crate::arguments::Arguments;
use crate::asset::Asset;

pub fn describe(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let path = arguments.first().ok_or("describe wants an asset")?;
    let asset = Asset::open(path, arguments.value("--skeleton"))?;
    let description = agent_animation_graph::describe(&asset.stage, &asset.scene, &asset.axes);
    if arguments.flag("--json") {
        println!("{}", serde_json::to_string_pretty(&description)?);
        return Ok(());
    }
    println!("source: {}", description.source);
    println!(
        "rate: {} time codes per second; the stage's animation is {}..{}",
        description.time_codes_per_second, description.time_range.0, description.time_range.1
    );
    println!("meshes: {}", description.meshes);
    for skeleton in &description.skeletons {
        println!(
            "skeleton {} (clip {})",
            skeleton.path,
            skeleton.clip.as_deref().unwrap_or("none")
        );
        println!(
            "  {:<40} {:<40} {:>24} {:>8}  stick",
            "joint", "parent", "rest world", "bone"
        );
        for joint in &skeleton.joints {
            println!(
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
        println!(
            "clip {}: {} joints, {} key times {first}..{last}, plays {:?}",
            clip.path,
            clip.joints,
            clip.key_times.len(),
            clip.playback_range
        );
    }
    for diagnostic in &description.diagnostics {
        println!("diagnostic: {diagnostic}");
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

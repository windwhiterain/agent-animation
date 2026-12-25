//! What a channel moves: for each blend shape target of the named channels,
//! the points it displaces, the box they sit in, and the way it pushes them.
//!
//! ```text
//! cargo run -p agent-usd --example face_probe -- <asset.usdc> [pattern]...
//! cargo run -p agent-usd --example face_probe -- <asset.usdc> --brief [pattern]...
//! cargo run -p agent-usd --example face_probe -- <asset.usdc> --list [pattern]...
//! ```
//!
//! Every channel whose name contains one of the patterns is printed (all of
//! them when no pattern is given). `--brief` prints one line per channel over
//! every mesh it moves; `--list` prints which channels have a target at all,
//! how many meshes and points. The box and the points are in the mesh's own
//! space, the space `MeshDef::positions` is in.

use agent_usd::{BlendShapeDef, CharacterScene, MeshDef, Stage};

struct Stats {
    count: usize,
    min: [f32; 3],
    max: [f32; 3],
    centroid: [f32; 3],
    mean_offset: [f32; 3],
    peak: (f32, [f32; 3], [f32; 3]),
}

impl Stats {
    fn empty() -> Self {
        Stats {
            count: 0,
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
            centroid: [0.0; 3],
            mean_offset: [0.0; 3],
            peak: (0.0, [0.0; 3], [0.0; 3]),
        }
    }

    fn add(&mut self, mesh: &MeshDef, shape: &BlendShapeDef) {
        for (index, offset) in shape.point_indices.iter().zip(&shape.offsets) {
            let point = mesh.positions[*index as usize];
            for axis in 0..3 {
                self.min[axis] = self.min[axis].min(point[axis]);
                self.max[axis] = self.max[axis].max(point[axis]);
                self.centroid[axis] += point[axis];
                self.mean_offset[axis] += offset[axis];
            }
            let length =
                (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2]).sqrt();
            if length > self.peak.0 {
                self.peak = (length, point, *offset);
            }
            self.count += 1;
        }
    }

    fn finish(mut self) -> Self {
        let count = self.count.max(1) as f32;
        for axis in 0..3 {
            self.centroid[axis] /= count;
            self.mean_offset[axis] /= count;
        }
        self
    }

    fn line(&self) -> String {
        format!(
            "{} points, box x {:.2}..{:.2} y {:.2}..{:.2} z {:.2}..{:.2}, \
             centre ({:.2},{:.2},{:.2}), mean offset ({:+.3},{:+.3},{:+.3}), \
             peak {:.3} at ({:.2},{:.2},{:.2}) -> ({:+.3},{:+.3},{:+.3})",
            self.count,
            self.min[0], self.max[0],
            self.min[1], self.max[1],
            self.min[2], self.max[2],
            self.centroid[0], self.centroid[1], self.centroid[2],
            self.mean_offset[0], self.mean_offset[1], self.mean_offset[2],
            self.peak.0,
            self.peak.1[0], self.peak.1[1], self.peak.1[2],
            self.peak.2[0], self.peak.2[1], self.peak.2[2],
        )
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let source = arguments.next().expect("an asset path");
    let mut arguments = arguments.peekable();
    let mut brief = false;
    let mut list = false;
    let mut dump = false;
    while let Some(argument) = arguments.peek() {
        match argument.as_str() {
            "--brief" => brief = true,
            "--list" => list = true,
            "--dump" => dump = true,
            _ => break,
        }
        arguments.next();
    }
    let patterns = arguments.collect::<Vec<_>>();
    let stage = Stage::open(&source).expect("open the stage");
    let scene = CharacterScene::import(&stage).expect("import the scene");
    let mut channels: Vec<&str> = Vec::new();
    for clip in &scene.clips {
        for channel in &clip.channels {
            channels.push(channel.as_str());
        }
    }
    channels.sort_unstable();
    channels.dedup();
    let matches = |channel: &str| {
        patterns.is_empty() || patterns.iter().any(|pattern| channel.contains(pattern.as_str()))
    };
    if list {
        // One line per channel: how many meshes carry a target for it and how
        // many points in all; "none" where no mesh does.
        for channel in &channels {
            if !matches(channel) {
                continue;
            }
            let mut meshes = 0usize;
            let mut points = 0usize;
            for mesh in &scene.meshes {
                for shape in &mesh.blend_shapes {
                    if shape.channel == *channel {
                        meshes += 1;
                        points += shape.point_indices.len();
                    }
                }
            }
            if meshes == 0 {
                println!("{channel}\tnone");
            } else {
                println!("{channel}\t{meshes} meshes\t{points} points");
            }
        }
        return;
    }
    for channel in channels {
        if !matches(channel) {
            continue;
        }
        if dump {
            for mesh in &scene.meshes {
                for shape in &mesh.blend_shapes {
                    if shape.channel != channel {
                        continue;
                    }
                    let short = mesh.path.rsplit('/').next().unwrap_or(&mesh.path);
                    println!("# {channel} {short}");
                    for (index, offset) in shape.point_indices.iter().zip(&shape.offsets) {
                        let point = mesh.positions[*index as usize];
                        println!(
                            "{},{},{},{},{},{}",
                            point[0], point[1], point[2], offset[0], offset[1], offset[2]
                        );
                    }
                }
            }
            continue;
        }
        if brief {
            let mut all = Stats::empty();
            let mut meshes = 0usize;
            for mesh in &scene.meshes {
                for shape in &mesh.blend_shapes {
                    if shape.channel == channel {
                        all.add(mesh, shape);
                        meshes += 1;
                    }
                }
            }
            if meshes == 0 {
                println!("{channel}: (no targets)");
            } else {
                println!("{channel}: {}", all.finish().line());
            }
            continue;
        }
        let mut printed = false;
        for mesh in &scene.meshes {
            for shape in &mesh.blend_shapes {
                if shape.channel != channel {
                    continue;
                }
                let mut stats = Stats::empty();
                stats.add(mesh, shape);
                let stats = stats.finish();
                let short = mesh.path.rsplit('/').next().unwrap_or(&mesh.path);
                if !printed {
                    println!("{channel}");
                    printed = true;
                }
                println!("  {short}: {}", stats.line());
            }
        }
        if !printed {
            println!("{channel}\n  (no mesh carries a target for it)");
        }
    }
}

//! The skeleton's own lines: one segment per joint from its parent's world
//! position to its own, and a point at every joint when asked.
//!
//! One implementation serves both viewers: the interactive viewport
//! (`agent-animation-host`) and the daemon's offscreen stills and clips
//! (`render_still` / `render_clip`). Both hand [`BoneLines`] the evaluated
//! skeletons and a [`BoneStyle`]; it builds the layer geometry and draws it as
//! a [`ShapeLayer`]. The viewport draws the hierarchy dim and without markers
//! while an agent's render asks for visible amber lines and joint points, but
//! the code, the projection and the layer shader are the same.
//!
//! It gets its own layer and no id pass: bones are not pickable.

use agent_animation::Evaluation;
use agent_editor::protocol::LayerFrame;
use agent_editor::{Color, GeometryBuilder, View};
use agent_renderer_core::Resources;
use agent_usd::{SkeletonDef, SkeletonPose};
use glam::Vec3;

use crate::layer::ShapeLayer;

/// Default bone colour: bright amber, distinct from skin, cloth and sky.
pub const DEFAULT_COLOR: [f32; 4] = [1.0, 190.0 / 255.0, 48.0 / 255.0, 1.0];
/// Default line thickness in pixels.
pub const DEFAULT_WIDTH: f32 = 2.0;
/// Default joint point radius in pixels.
pub const DEFAULT_RADIUS: f32 = 3.0;

/// How the skeleton's topology is drawn over a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneStyle {
    /// Draw a segment from each joint's parent to the joint.
    pub lines: bool,
    /// Draw a point at every selected joint.
    pub dots: bool,
    /// Red, green, blue and alpha, each in 0..1.
    pub color: [f32; 4],
    /// Segment width in pixels.
    pub width: f32,
    /// Point radius in pixels.
    pub radius: f32,
    /// Joint names to draw; empty draws every joint.
    pub joints: Vec<String>,
    /// Skeleton paths to draw; empty draws every skeleton.
    pub skeletons: Vec<String>,
}

impl Default for BoneStyle {
    fn default() -> Self {
        Self {
            lines: true,
            dots: true,
            color: DEFAULT_COLOR,
            width: DEFAULT_WIDTH,
            radius: DEFAULT_RADIUS,
            joints: Vec::new(),
            skeletons: Vec::new(),
        }
    }
}

/// What one update selected, for callers and tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoneReport {
    /// The skeletons that were drawn.
    pub skeletons: Vec<String>,
    /// How many joints the selection named.
    pub joints: usize,
    /// How many parent-to-child segments the selection named.
    pub segments: usize,
}

/// One skeleton layer: the geometry of the bones and the frame that draws it.
pub struct BoneLines {
    layer: ShapeLayer,
}

impl BoneLines {
    pub fn new(namespace: u32) -> Self {
        Self {
            layer: ShapeLayer::new(namespace),
        }
    }

    /// The shapes of the last update.
    #[cfg(test)]
    pub(crate) fn geometry(&self) -> &agent_editor::Geometry {
        self.layer.geometry()
    }

    /// Rebuild the lines from the evaluated skeletons. `definitions` and
    /// `poses` are parallel. The style's `joints` and `skeletons` filters name
    /// what to draw — a name is a path or a path suffix on a `/` boundary
    /// (`Hand` names `root/.../Hand`) — and a name that matches nothing is an
    /// error rather than a silent empty frame. Cheap enough (one segment per
    /// joint) to do whenever the pose changed rather than to diff.
    pub fn update(
        &mut self,
        definitions: &[SkeletonDef],
        poses: &[SkeletonPose],
        style: &BoneStyle,
    ) -> Result<BoneReport, String> {
        let selections = select(definitions, &style.skeletons, &style.joints)?;
        let color = Color(style.color);
        let mut builder = GeometryBuilder::default();
        let mut report = BoneReport::default();
        for (index, selected) in &selections {
            let definition = &definitions[*index];
            let pose = poses.get(*index).ok_or_else(|| {
                format!(
                    "the frame has no evaluated pose for skeleton {}",
                    definition.path
                )
            })?;
            let positions = pose
                .world
                .iter()
                .map(|matrix| matrix.w_axis.truncate())
                .collect::<Vec<Vec3>>();
            report.skeletons.push(definition.path.clone());
            report.joints += selected.len();
            for &joint in selected {
                let Some(parent) = parent_of(definition, joint) else {
                    continue;
                };
                report.segments += 1;
                if !style.lines {
                    continue;
                }
                let (Some(from), Some(to)) = (positions.get(parent), positions.get(joint)) else {
                    continue;
                };
                builder.segment(*from, *to, color, 0, style.width);
            }
            if style.dots {
                for &joint in selected {
                    let Some(position) = positions.get(joint) else {
                        continue;
                    };
                    builder.point(*position, style.radius, color, 0);
                }
            }
        }
        self.layer.set_geometry(builder.finish());
        Ok(report)
    }

    /// Rebuild from an [`Evaluation`], the whole scene's skeletons.
    pub fn update_evaluation(
        &mut self,
        definitions: &[SkeletonDef],
        evaluation: &Evaluation,
        style: &BoneStyle,
    ) -> Result<BoneReport, String> {
        self.update(definitions, &evaluation.skeletons, style)
    }

    /// The frame this layer wants drawn, given the camera.
    pub fn layer_frame(&mut self, view: View) -> LayerFrame {
        self.layer.layer_frame(view)
    }

    /// [`BoneLines::layer_frame`] for a caller holding a plain view-projection
    /// matrix rather than an `agent-editor` [`View`].
    pub fn layer_frame_for(
        &mut self,
        width: u32,
        height: u32,
        view_projection: glam::Mat4,
    ) -> LayerFrame {
        self.layer.layer_frame_for(width, height, view_projection)
    }

    /// Mount this frame's changed resources into the renderer's resource set.
    pub fn apply(&mut self, frame: &LayerFrame, resources: &mut Resources) {
        self.layer.apply(frame, resources);
    }
}

/// The skeletons and joints a filter names, in drawing order: one entry per
/// chosen skeleton with its selected joint indices. A filter naming nothing
/// the asset has is an error.
pub(crate) fn select(
    definitions: &[SkeletonDef],
    skeletons: &[String],
    joints: &[String],
) -> Result<Vec<(usize, Vec<usize>)>, String> {
    if definitions.is_empty() {
        return Err("the asset has no skeleton to draw".into());
    }
    for name in skeletons {
        if !definitions
            .iter()
            .any(|definition| name_matches(name, &definition.path))
        {
            return Err(format!(
                "the asset has no skeleton {name}; it has {}",
                definitions
                    .iter()
                    .map(|definition| definition.path.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    let mut chosen = Vec::new();
    for (index, definition) in definitions.iter().enumerate() {
        if skeletons.is_empty()
            || skeletons
                .iter()
                .any(|name| name_matches(name, &definition.path))
        {
            chosen.push(index);
        }
    }
    if chosen.is_empty() {
        return Err("the skeleton filter selected no skeleton".into());
    }

    let mut selections = Vec::with_capacity(chosen.len());
    let mut matched = vec![false; joints.len()];
    for &index in &chosen {
        let definition = &definitions[index];
        let mut selected = Vec::new();
        if joints.is_empty() {
            selected.extend(0..definition.joints.len());
        } else {
            for (request, name) in joints.iter().enumerate() {
                for (joint, joint_name) in definition.joints.iter().enumerate() {
                    if name_matches(name, joint_name) {
                        matched[request] = true;
                        if !selected.contains(&joint) {
                            selected.push(joint);
                        }
                    }
                }
            }
        }
        selections.push((index, selected));
    }
    for (request, name) in joints.iter().enumerate() {
        if !matched[request] {
            return Err(format!("the selected skeletons have no joint {name}"));
        }
    }
    Ok(selections)
}

/// A joint's parent when it has one that is another joint of the same rig.
fn parent_of(definition: &SkeletonDef, joint: usize) -> Option<usize> {
    let parent = usize::try_from(definition.parents.get(joint).copied()?).ok()?;
    (parent < joint && parent < definition.joints.len()).then_some(parent)
}

/// Whether a filter name names this joint or skeleton path: the exact path, or
/// a path suffix on a `/` boundary (`Hand` names `root/.../Hand`, `pig/spine`
/// names `root/pig/spine`, and a longer path keeps its whole prefix).
pub fn name_matches(requested: &str, path: &str) -> bool {
    let requested = requested.trim().trim_matches('/');
    let path = path.trim_matches('/');
    if requested.is_empty() {
        return false;
    }
    path == requested || path.ends_with(&format!("/{requested}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_editor::{VERTEX_STRIDE, VERTICES_PER_SHAPE};
    use agent_renderer_core::{Pass, Resources};
    use glam::Mat4;

    fn skeleton(path: &str, joints: &[&str], parents: &[i32]) -> SkeletonDef {
        SkeletonDef {
            path: path.to_owned(),
            joints: joints.iter().map(|name| (*name).to_owned()).collect(),
            parents: parents.to_vec(),
            bind: Vec::new(),
            rest_local: Vec::new(),
            to_world: Mat4::IDENTITY,
            clip: None,
        }
    }

    fn pose(points: &[Vec3]) -> SkeletonPose {
        SkeletonPose {
            world: points
                .iter()
                .map(|point| Mat4::from_translation(*point))
                .collect(),
            skinning: Vec::new(),
            local: Vec::new(),
        }
    }

    fn view(width: u32, height: u32) -> View {
        View {
            width,
            height,
            view_projection: Mat4::IDENTITY.to_cols_array(),
        }
    }

    fn lines_only() -> BoneStyle {
        BoneStyle {
            dots: false,
            ..BoneStyle::default()
        }
    }

    #[test]
    fn a_root_draws_nothing_and_every_other_joint_draws_one_bone() {
        let definitions = [skeleton("/Rig", &["a", "b", "c", "d"], &[-1, 0, 1, 1])];
        let poses = [pose(&[
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(1.0, 0.0, 3.0),
        ])];
        let mut bones = BoneLines::new(3);
        let report = bones
            .update(&definitions, &poses, &lines_only())
            .expect("update");
        assert_eq!(report.joints, 4);
        assert_eq!(report.segments, 3);
        // Three joints have a parent, so three segments of six vertices each.
        assert_eq!(bones.geometry().shape_count, 3);
        assert_eq!(bones.geometry().vertex_count(), 18);
        assert_eq!(bones.geometry().vertices.len(), 18 * VERTEX_STRIDE);
    }

    #[test]
    fn a_parent_that_is_not_a_joint_is_skipped_rather_than_guessed() {
        let definitions = [skeleton("/Rig", &["a", "b"], &[-1, 7])];
        let poses = [pose(&[Vec3::ZERO, Vec3::X])];
        let mut bones = BoneLines::new(3);
        let report = bones
            .update(&definitions, &poses, &lines_only())
            .expect("update");
        assert_eq!(report.segments, 0);
        assert_eq!(bones.geometry().shape_count, 0);
    }

    #[test]
    fn dots_add_a_point_at_every_selected_joint() {
        let definitions = [skeleton("/Rig", &["a", "b"], &[-1, 0])];
        let poses = [pose(&[Vec3::ZERO, Vec3::X])];
        let mut bones = BoneLines::new(3);
        let only_dots = BoneStyle {
            lines: false,
            ..BoneStyle::default()
        };
        bones
            .update(&definitions, &poses, &only_dots)
            .expect("update");
        assert_eq!(bones.geometry().shape_count, 2);
        bones
            .update(&definitions, &poses, &BoneStyle::default())
            .expect("update");
        // One segment plus two dots.
        assert_eq!(bones.geometry().shape_count, 3);
    }

    #[test]
    fn a_joint_filter_draws_the_named_joint_and_its_bone() {
        let definitions = [skeleton(
            "/Rig",
            &["root/pelvis", "root/pelvis/spine", "root/pelvis/spine/Head"],
            &[-1, 0, 1],
        )];
        let poses = [pose(&[
            Vec3::new(-0.5, -0.5, 0.0),
            Vec3::ZERO,
            Vec3::new(0.5, 0.5, 0.0),
        ])];
        let style = BoneStyle {
            joints: vec!["Head".to_owned()],
            ..BoneStyle::default()
        };
        let mut bones = BoneLines::new(3);
        let report = bones.update(&definitions, &poses, &style).expect("update");
        assert_eq!(report.joints, 1);
        // Head has a parent (spine): the bone spine->Head is drawn with it,
        // even though spine is not selected.
        assert_eq!(report.segments, 1);
        assert_eq!(bones.geometry().shape_count, 2);
    }

    #[test]
    fn an_unknown_joint_or_skeleton_is_an_error() {
        let definitions = [skeleton("/Rig", &["root", "child"], &[-1, 0])];
        let poses = [pose(&[Vec3::ZERO, Vec3::X])];
        let mut bones = BoneLines::new(3);
        let error = bones
            .update(
                &definitions,
                &poses,
                &BoneStyle {
                    joints: vec!["nope".to_owned()],
                    ..BoneStyle::default()
                },
            )
            .unwrap_err();
        assert!(error.contains("no joint nope"), "{error}");
        let error = bones
            .update(
                &definitions,
                &poses,
                &BoneStyle {
                    skeletons: vec!["/Other".to_owned()],
                    ..BoneStyle::default()
                },
            )
            .unwrap_err();
        assert!(error.contains("no skeleton /Other"), "{error}");
    }

    #[test]
    fn skeleton_filter_matches_the_path_or_its_last_component() {
        let definitions = [
            skeleton("/World/A/Armature", &["root"], &[-1]),
            skeleton("/World/B/Armature", &["root"], &[-1]),
        ];
        let poses = [pose(&[Vec3::new(-0.5, 0.0, 0.0)]), pose(&[Vec3::X])];
        let mut bones = BoneLines::new(3);
        let report = bones
            .update(
                &definitions,
                &poses,
                &BoneStyle {
                    skeletons: vec!["/World/B/Armature".to_owned()],
                    ..BoneStyle::default()
                },
            )
            .expect("update");
        assert_eq!(report.skeletons, vec!["/World/B/Armature".to_owned()]);
        assert_eq!(report.joints, 1);
        let report = bones
            .update(
                &definitions,
                &poses,
                &BoneStyle {
                    skeletons: vec!["Armature".to_owned()],
                    ..BoneStyle::default()
                },
            )
            .expect("update");
        assert_eq!(
            report.skeletons,
            vec![
                "/World/A/Armature".to_owned(),
                "/World/B/Armature".to_owned()
            ]
        );
    }

    #[test]
    fn the_vertex_color_carries_the_style_alpha() {
        let definitions = [skeleton("/Rig", &["root"], &[-1])];
        let poses = [pose(&[Vec3::ZERO])];
        let style = BoneStyle {
            lines: false,
            dots: true,
            color: [1.0, 0.5, 0.25, 0.5],
            radius: 4.0,
            ..BoneStyle::default()
        };
        let mut bones = BoneLines::new(3);
        bones.update(&definitions, &poses, &style).expect("update");
        let floats = bones
            .geometry()
            .vertices
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect::<Vec<_>>();
        // position (3), then colour (4).
        assert_eq!(&floats[3..7], &[1.0, 0.5, 0.25, 0.5]);
        // The point carries its radius in `size`.
        assert_eq!(floats[14], 4.0);
    }

    #[test]
    fn layer_frames_send_only_what_changed() {
        let definitions = [skeleton("/Rig", &["a", "b"], &[-1, 0])];
        let poses = [pose(&[Vec3::ZERO, Vec3::X])];
        let style = lines_only();
        let mut bones = BoneLines::new(3);
        let mut resources = Resources::default();
        bones.update(&definitions, &poses, &style).expect("update");
        let first = bones.layer_frame(view(32, 32));
        assert_eq!(first.buffers.len(), 2);
        assert_eq!(first.textures.len(), 2);
        bones.apply(&first, &mut resources);
        assert_eq!(resources.buffers().count(), 2);
        assert_eq!(resources.textures().count(), 2);

        let same = bones.layer_frame(view(32, 32));
        assert!(same.buffers.is_empty(), "an unchanged frame uploads nothing");
        assert!(same.textures.is_empty());
        bones.apply(&same, &mut resources);
        assert_eq!(resources.buffers().count(), 2);

        let moved = [pose(&[Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0)])];
        bones.update(&definitions, &moved, &style).expect("update");
        let rebuilt = bones.layer_frame(view(32, 32));
        assert_eq!(rebuilt.buffers.len(), 1, "the shape buffer changed");
        bones.apply(&rebuilt, &mut resources);
        assert_eq!(
            resources.buffers().count(),
            2,
            "a same-length rewrite keeps the buffer identity"
        );

        let resized = bones.layer_frame(view(64, 32));
        assert_eq!(resized.textures.len(), 2, "the layer textures were resized");
        assert_eq!(resized.buffers.len(), 1, "the camera uniform moved");
        bones.apply(&resized, &mut resources);
        assert_eq!(resources.buffers().count(), 2);
        assert_eq!(resources.textures().count(), 2);
    }

    #[test]
    fn the_layer_pass_draws_the_whole_shape_buffer() {
        let definitions = [skeleton("/Rig", &["a", "b"], &[-1, 0])];
        let poses = [pose(&[Vec3::ZERO, Vec3::X])];
        let mut bones = BoneLines::new(3);
        bones
            .update(&definitions, &poses, &BoneStyle::default())
            .expect("update");
        let frame = bones.layer_frame(view(32, 32));
        assert_eq!(frame.color_passes.len(), 1);
        assert!(frame.id_passes.is_empty(), "bones are not pickable");
        let pass = match &frame.color_passes[0] {
            Pass::Draw(draw) => draw,
            _ => panic!("the bone layer is a draw pass"),
        };
        assert_eq!(pass.vertex_count, 3 * VERTICES_PER_SHAPE);
    }
}

//! The {T, R} curves of the joint on screen: two polylines through the world,
//! one per component, exactly as `agent_animation` sampled them — plus, for
//! every rotation key, the stick it swings and the twist it carries.
//!
//! The points on the curves are editor groups — `agent-editor` draws those and
//! picks them — so this layer draws only the lines: the curves themselves, and
//! the two lines from each key point to its swing and twist markers. Nothing
//! here is pickable; like the bone lines it gets its own namespace and no id
//! pass.

use agent_animation::{Curve, JointCurves, TwistCurve};
use agent_editor::gizmo::twist_color;
use agent_editor::{
    BufferUpdate, Color, Geometry, GeometryBuilder, LayerFrame, TextureUpdate, View, layer,
};
use agent_editor_host::LayerMount;
use agent_renderer::Resources;

/// Where the joint is over the clip, and the colour of its points.
pub(crate) const TRANSLATION_COLOR: Color = Color::new(0.15, 0.85, 0.9, 1.0);

/// Which way its stick points over the clip, and the colour of its markers.
pub(crate) const ROTATION_COLOR: Color = Color::new(1.0, 0.85, 0.15, 1.0);

/// Wide enough to read as a curve beside the 1.4-pixel bone lines.
const CURVE_WIDTH: f32 = 1.8;

/// The lines from a key point to its swing and twist markers: thinner than the
/// curves they hang off, and dimmer, because they are drawing and not handles.
const SPOKE_WIDTH: f32 = 1.1;

/// How faint a curve as authored is drawn once a remapped one is drawn over
/// it. It stays on screen — its keys and the time curve's control points stand
/// on it — but it is no longer what plays.
const AUTHORED_ALPHA: f32 = 0.3;

pub struct CurveLines {
    mount: LayerMount,
    namespace: u32,
    frame: u64,
    shape_revision: u64,
    camera_revision: u64,
    texture_revision: u64,
    geometry: Geometry,
    /// Set when `update` produced different lines from the last frame's.
    shape_dirty: bool,
    last_view: Option<View>,
    last_size: Option<(u32, u32)>,
}

impl CurveLines {
    pub fn new(namespace: u32) -> Self {
        Self {
            mount: LayerMount::new(layer::program(namespace)),
            namespace,
            frame: 0,
            shape_revision: 0,
            camera_revision: 0,
            texture_revision: 0,
            geometry: Geometry::default(),
            shape_dirty: true,
            last_view: None,
            last_size: None,
        }
    }

    /// Replace the curves on screen, one entry per open joint — an empty slice
    /// clears them. The geometry is
    /// rebuilt every time and compared with the last: a curve only changes
    /// when a key moves, another joint comes on screen, or the zoom changes the
    /// length of the stick it rides.
    pub fn update(&mut self, curves: &[JointCurves]) {
        let geometry = lines(curves);
        self.shape_dirty |= geometry != self.geometry;
        self.geometry = geometry;
    }

    /// How many segments are drawn.
    #[cfg(test)]
    pub fn segment_count(&self) -> u32 {
        self.geometry.shape_count
    }

    /// The frame this layer wants drawn, given the camera.
    ///
    /// Same shape as `Editor::layer_frame`: buffers go out only when their
    /// contents changed, and the pass count follows the geometry.
    pub fn layer_frame(&mut self, view: View) -> LayerFrame {
        let view_changed = self.last_view != Some(view);
        let size = (view.width, view.height);
        let size_changed = self.last_size != Some(size);
        if view_changed || size_changed || self.shape_dirty {
            self.frame = self.frame.saturating_add(1);
        }

        let mut buffers = Vec::new();
        if self.shape_dirty {
            // The first frame has to upload the geometry even if it is empty,
            // so the buffer exists before a pass names it.
            self.shape_dirty = false;
            self.shape_revision = self.shape_revision.saturating_add(1);
            buffers.push(BufferUpdate {
                buffer: layer::shape_buffer(self.namespace),
                revision: self.shape_revision,
                bytes: self.geometry.vertices.clone(),
            });
        }
        if view_changed {
            self.camera_revision = self.camera_revision.saturating_add(1);
            buffers.push(BufferUpdate {
                buffer: layer::camera_buffer(self.namespace),
                revision: self.camera_revision,
                bytes: layer::camera_uniform(view).to_vec(),
            });
        }

        let mut textures = Vec::new();
        if size_changed {
            self.texture_revision = self.texture_revision.saturating_add(1);
            for texture in [
                layer::depth_texture(self.namespace),
                layer::id_texture(self.namespace),
            ] {
                textures.push(TextureUpdate {
                    texture,
                    revision: self.texture_revision,
                    width: view.width,
                    height: view.height,
                });
            }
        }

        let frame = LayerFrame {
            frame: self.frame,
            view,
            buffers,
            textures,
            color_passes: layer::build_passes(self.namespace, self.geometry.vertex_count(), false),
            id_passes: Vec::new(),
            pick: None,
        };
        self.last_view = Some(view);
        self.last_size = Some(size);
        frame
    }

    pub fn apply(&mut self, frame: &LayerFrame, resources: &mut Resources) {
        self.mount.apply(frame, resources);
    }
}

/// The two polylines — as authored, and as remapped where a time curve says
/// so — and, for every rotation key, the line from its point to the swing
/// marker and the line from it to the twist marker, the latter coloured the
/// way the SO3 gizmo colours its dial.
fn lines(curves: &[JointCurves]) -> Geometry {
    let mut builder = GeometryBuilder::default();
    for curves in curves {
        // A curve whose time curve is the identity is drawn once. Once it is
        // remapped the curve as authored goes faint and the remapped one is
        // drawn over it at full strength.
        let authored = |remapped: &Curve| {
            if remapped.points.is_empty() {
                1.0
            } else {
                AUTHORED_ALPHA
            }
        };
        builder.polyline(
            &curves.translation.points,
            TRANSLATION_COLOR.with_alpha(authored(&curves.remapped_translation)),
            0,
            CURVE_WIDTH,
        );
        builder.polyline(
            &curves.remapped_translation.points,
            TRANSLATION_COLOR,
            0,
            CURVE_WIDTH,
        );
        builder.polyline(
            &curves.rotation.points,
            ROTATION_COLOR.with_alpha(authored(&curves.remapped_rotation)),
            0,
            CURVE_WIDTH,
        );
        builder.polyline(
            &curves.remapped_rotation.points,
            ROTATION_COLOR,
            0,
            CURVE_WIDTH,
        );
        twist_trail(
            &mut builder,
            &curves.twist,
            authored(&curves.remapped_rotation),
        );
        twist_trail(&mut builder, &curves.remapped_twist, 1.0);
        for markers in &curves.markers {
            builder.segment(
                markers.position,
                markers.swing,
                ROTATION_COLOR.with_alpha(0.55),
                0,
                SPOKE_WIDTH,
            );
            builder.segment(
                markers.position,
                markers.twist,
                twist_color(markers.twist_angle).with_alpha(0.85),
                0,
                SPOKE_WIDTH,
            );
        }
    }
    builder.finish()
}

/// The twist trail, one segment a sample, coloured the way the SO3 gizmo
/// colours its dial: red for positive twist, white for none, blue for
/// negative.
fn twist_trail(builder: &mut GeometryBuilder, twist: &TwistCurve, alpha: f32) {
    for (index, pair) in twist.points.windows(2).enumerate() {
        let angle = match (twist.angles.get(index), twist.angles.get(index + 1)) {
            (Some(from), Some(to)) => (from + to) * 0.5,
            _ => 0.0,
        };
        builder.segment(
            pair[0],
            pair[1],
            twist_color(angle).with_alpha(alpha),
            0,
            CURVE_WIDTH,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_animation::{Curve, KeyMarkers, TwistCurve};
    use glam::Vec3;

    fn curve(points: &[[f32; 3]]) -> Curve {
        Curve {
            points: points
                .iter()
                .map(|point| Vec3::from_array(*point))
                .collect(),
            parameters: Vec::new(),
        }
    }

    /// Every shape in the geometry, as the two ends it joins and its colour.
    fn segments(geometry: &Geometry) -> Vec<(Vec3, Vec3, Color)> {
        (0..geometry.shape_count as usize)
            .map(|shape| {
                let base = shape * 6 * agent_editor::VERTEX_STRIDE;
                let floats = geometry.vertices[base..base + agent_editor::VERTEX_STRIDE]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|bytes| f32::from_le_bytes(*bytes))
                    .collect::<Vec<_>>();
                (
                    Vec3::new(floats[0], floats[1], floats[2]),
                    Vec3::new(floats[11], floats[12], floats[13]),
                    Color([floats[3], floats[4], floats[5], floats[6]]),
                )
            })
            .collect()
    }

    fn joint_curves() -> JointCurves {
        JointCurves {
            joint: 0,
            translation: curve(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 1.0, 0.0]]),
            rotation: curve(&[[0.0, 0.0, 1.0], [0.0, 1.0, 1.0]]),
            twist: TwistCurve {
                points: vec![Vec3::new(0.3, 0.0, 0.0), Vec3::new(0.3, 0.0, 1.0)],
                angles: vec![0.0, -0.4],
            },
            nodes: Vec::new(),
            markers: vec![
                KeyMarkers {
                    time: 0.0,
                    position: Vec3::ZERO,
                    swing: Vec3::new(0.0, 0.0, 1.0),
                    twist: Vec3::new(0.5, 0.0, 0.0),
                    twist_angle: 0.0,
                },
                KeyMarkers {
                    time: 1.0,
                    position: Vec3::new(0.0, 0.0, 1.0),
                    swing: Vec3::new(0.0, 1.0, 1.0),
                    twist: Vec3::new(0.5, 0.0, 1.0),
                    twist_angle: -0.4,
                },
            ],
            ..JointCurves::default()
        }
    }

    #[test]
    fn each_curve_and_each_key_marker_is_drawn() {
        // Two segments along the translation curve, one along the rotation
        // curve, one along the twist trail, and a stick and a twist for each of
        // the two rotation keys: eight in all, six vertices each.
        let geometry = lines(&[joint_curves()]);
        assert_eq!(geometry.shape_count, 8);
        assert_eq!(geometry.vertex_count(), 48);
        assert_eq!(geometry.vertices.len(), 48 * agent_editor::VERTEX_STRIDE);
    }

    #[test]
    fn a_remapped_curve_is_drawn_over_the_faint_one_it_was_read_from() {
        let mut curves = joint_curves();
        curves.remapped_translation = curve(&[[0.5, 0.0, 0.0], [1.5, 0.0, 0.0]]);
        let geometry = lines(&[curves]);
        // The eight a joint's curves are drawn as, and the remapped curve's one.
        assert_eq!(geometry.shape_count, 9);
        let drawn = segments(&geometry);
        let has = |a: [f32; 3], b: [f32; 3], color: Color| {
            drawn.iter().any(|(from, to, found)| {
                *from == Vec3::from_array(a) && *to == Vec3::from_array(b) && *found == color
            })
        };
        // The translation as authored is faint now; the remapped one is not.
        let faint = TRANSLATION_COLOR.with_alpha(AUTHORED_ALPHA);
        assert!(has([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], faint));
        assert!(has([1.0, 0.0, 0.0], [2.0, 1.0, 0.0], faint));
        assert!(has([0.5, 0.0, 0.0], [1.5, 0.0, 0.0], TRANSLATION_COLOR));
        // The rotation's time curve is the identity, so it is drawn once, at
        // full strength, and so is its twist.
        assert!(has([0.0, 0.0, 1.0], [0.0, 1.0, 1.0], ROTATION_COLOR));
        assert!(has([0.3, 0.0, 0.0], [0.3, 0.0, 1.0], twist_color(-0.2)));
    }

    #[test]
    fn a_joint_off_screen_draws_nothing() {
        assert!(lines(&[]).is_empty());
        // A component held at one value is a single point, not a segment.
        let held = JointCurves {
            joint: 0,
            translation: curve(&[[1.0, 2.0, 3.0]]),
            ..JointCurves::default()
        };
        assert!(lines(&[held]).is_empty());
    }

    #[test]
    fn the_lines_are_uploaded_only_when_they_change() {
        let mut layer = CurveLines::new(4);
        let view = View {
            width: 64,
            height: 48,
            view_projection: [0.0; 16],
        };
        layer.update(&[joint_curves()]);
        let first = layer.layer_frame(view);
        assert_eq!(first.buffers.len(), 2, "the shape and the camera");
        assert_eq!(first.textures.len(), 2);
        assert_eq!(layer.segment_count(), 8);

        // The same curves again: nothing to upload.
        layer.update(&[joint_curves()]);
        let again = layer.layer_frame(view);
        assert!(again.buffers.is_empty() && again.textures.is_empty());
        assert_eq!(layer.segment_count(), 8);

        // Another joint's curves, with no rotation keys.
        let mut other = joint_curves();
        other.translation = curve(&[[0.0, 0.0, 0.0], [0.0, 0.0, 5.0]]);
        other.markers.clear();
        other.twist = TwistCurve::default();
        layer.update(&[other]);
        let changed = layer.layer_frame(view);
        assert_eq!(changed.buffers.len(), 1, "only the shape");
        assert_eq!(layer.segment_count(), 2);

        // And off screen.
        layer.update(&[]);
        assert_eq!(layer.segment_count(), 0);
        let cleared = layer.layer_frame(view);
        assert_eq!(cleared.buffers.len(), 1);
        assert_eq!(
            cleared.color_passes.len(),
            1,
            "still a pass, drawing nothing"
        );
    }

    #[test]
    fn a_curve_is_not_pickable() {
        let mut layer = CurveLines::new(4);
        layer.update(&[joint_curves()]);
        let frame = layer.layer_frame(View {
            width: 64,
            height: 48,
            view_projection: [0.0; 16],
        });
        assert!(frame.id_passes.is_empty(), "a curve has no group id");
        assert_eq!(frame.pick, None);
    }
}

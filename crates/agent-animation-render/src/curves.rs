//! The {T, R} curves of a joint: two polylines through the world, one per
//! component, exactly as `agent_animation` sampled them — plus, for every
//! rotation key, the stick it swings and the twist it carries.
//!
//! One implementation serves both viewers: the interactive viewport
//! (`agent-animation-host`) draws the open joint's curves, and the daemon's
//! stills and clips (`render_still` / `render_clip`) draw the curves of the
//! joints an agent asked for. Both go through [`CurveLines`], a
//! [`ShapeLayer`] like the skeleton's [`crate::BoneLines`].
//!
//! The points on the curves are editor groups — `agent-editor` draws those and
//! picks them — so this layer draws only the lines: the curves themselves, and
//! the two lines from each key point to its swing and twist markers. Nothing
//! here is pickable; like the bone lines it gets its own namespace and no id
//! pass.

use agent_animation::{Curve, JointCurves, TwistCurve};
use agent_editor::gizmo::twist_color;
use agent_editor::protocol::LayerFrame;
use agent_editor::{Color, Geometry, GeometryBuilder, View};
use agent_renderer_core::Resources;

use crate::layer::ShapeLayer;

/// Where the joint is over the clip, and the colour of its points.
pub const TRANSLATION_COLOR: Color = Color::new(0.15, 0.85, 0.9, 1.0);

/// Which way its stick points over the clip, and the colour of its markers.
pub const ROTATION_COLOR: Color = Color::new(1.0, 0.85, 0.15, 1.0);

/// Wide enough to read as a curve beside the 1.4-pixel bone lines.
pub const CURVE_WIDTH: f32 = 1.8;

/// The lines from a key point to its swing and twist markers: thinner than the
/// curves they hang off, and dimmer, because they are drawing and not handles.
pub const SPOKE_WIDTH: f32 = 1.1;

/// How faint a curve as authored is drawn once a remapped one is drawn over
/// it. It stays on screen — its keys and the time curve's control points stand
/// on it — but it is no longer what plays.
const AUTHORED_ALPHA: f32 = 0.3;

/// The colour of a joint's key point, the position node at every key time
/// (the editor's `KEY_SCHEMA` at its first controller).
pub const KEY_NODE_COLOR: Color = TRANSLATION_COLOR;

/// The colour of a time curve's control point (the editor's `TIME_SCHEMA` at
/// its first controller).
pub const TIME_NODE_COLOR: Color = Color::PURPLE;

/// Default node handle radius in pixels, matching the viewport's points.
pub const NODE_RADIUS: f32 = 2.5;

/// How much further out a time node's ring sits than a key node's fill; the
/// dark rim of the key handle fits in the gap.
const TIME_NODE_GAP: f32 = 3.0;
/// The thickness of that ring in pixels.
const TIME_NODE_WIDTH: f32 = 1.5;

/// Which parts of a joint's curves are drawn, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveStyle {
    /// The joint's own path over the clip.
    pub translation: bool,
    /// The swing trail: where its stick points over the clip.
    pub rotation: bool,
    /// The twist trail: where its dial's marker sits.
    pub twist: bool,
    /// The stick and twist spokes at every rotation key.
    pub markers: bool,
    /// The joint's key points: one handle at its position on every key time.
    pub nodes: bool,
    /// The time curves' control points.
    pub time_nodes: bool,
    /// Curve line width in pixels; the marker spokes keep their ratio to it.
    pub width: f32,
    /// Node handle radius in pixels; the dark rim adds a pixel and a half.
    pub node_radius: f32,
    /// Scales the alpha of every line drawn.
    pub alpha: f32,
}

impl Default for CurveStyle {
    fn default() -> Self {
        Self {
            translation: true,
            rotation: true,
            twist: true,
            markers: true,
            nodes: true,
            time_nodes: true,
            width: CURVE_WIDTH,
            node_radius: NODE_RADIUS,
            alpha: 1.0,
        }
    }
}

/// One curve layer: the geometry of a set of joints' curves and the frame that
/// draws it.
pub struct CurveLines {
    layer: ShapeLayer,
}

impl CurveLines {
    pub fn new(namespace: u32) -> Self {
        Self {
            layer: ShapeLayer::new(namespace),
        }
    }

    /// Replace the curves on screen, one entry per joint — an empty slice
    /// clears them. The geometry is rebuilt every time and compared with the
    /// last: a curve only changes when a key moves, another joint comes on
    /// screen, or the zoom changes the length of the stick it rides.
    pub fn update(&mut self, curves: &[JointCurves], style: &CurveStyle) {
        self.layer.set_geometry(lines(curves, style));
    }

    /// How many shapes are drawn (one per segment).
    pub fn segment_count(&self) -> u32 {
        self.layer.geometry().shape_count
    }

    /// The frame this layer wants drawn, given the camera.
    pub fn layer_frame(&mut self, view: View) -> LayerFrame {
        self.layer.layer_frame(view)
    }

    /// [`CurveLines::layer_frame`] for a caller holding a plain
    /// view-projection matrix rather than an `agent-editor` [`View`].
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

/// The two polylines — as authored, and as remapped where a time curve says
/// so — and, for every rotation key, the line from its point to the swing
/// marker and the line from it to the twist marker, the latter coloured the
/// way the SO3 gizmo colours its dial.
fn lines(curves: &[JointCurves], style: &CurveStyle) -> Geometry {
    let mut builder = GeometryBuilder::default();
    let spoke = style.width * SPOKE_WIDTH / CURVE_WIDTH;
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
        let tint = |color: Color, alpha: f32| color.with_alpha(alpha * style.alpha);
        if style.translation {
            builder.polyline(
                &curves.translation.points,
                tint(
                    TRANSLATION_COLOR,
                    authored(&curves.remapped_translation),
                ),
                0,
                style.width,
            );
            builder.polyline(
                &curves.remapped_translation.points,
                tint(TRANSLATION_COLOR, 1.0),
                0,
                style.width,
            );
        }
        if style.rotation {
            builder.polyline(
                &curves.rotation.points,
                tint(ROTATION_COLOR, authored(&curves.remapped_rotation)),
                0,
                style.width,
            );
            builder.polyline(
                &curves.remapped_rotation.points,
                tint(ROTATION_COLOR, 1.0),
                0,
                style.width,
            );
        }
        if style.twist {
            twist_trail(
                &mut builder,
                &curves.twist,
                authored(&curves.remapped_rotation),
                style,
            );
            twist_trail(&mut builder, &curves.remapped_twist, 1.0, style);
        }
        if style.markers {
            for markers in &curves.markers {
                if style.rotation {
                    builder.segment(
                        markers.position,
                        markers.swing,
                        tint(ROTATION_COLOR, 0.55),
                        0,
                        spoke,
                    );
                }
                if style.twist {
                    builder.segment(
                        markers.position,
                        markers.twist,
                        tint(twist_color(markers.twist_angle), 0.85),
                        0,
                        spoke,
                    );
                }
            }
        }
        // The two handles the viewport's editor layer draws for the same curves:
        // the joint's key points (a filled handle, the position at every key
        // time) and the time curves' control points (a ring around them, so
        // both stay readable where a seeded identity time curve puts them on
        // top of each other).
        if style.nodes {
            for node in &curves.nodes {
                builder.handle(
                    node.position,
                    style.node_radius,
                    tint(KEY_NODE_COLOR, 1.0),
                    0,
                );
            }
        }
        if style.time_nodes {
            for node in &curves.time_nodes {
                builder.ring(
                    node.position,
                    style.node_radius + TIME_NODE_GAP,
                    TIME_NODE_WIDTH,
                    tint(TIME_NODE_COLOR, 1.0),
                    0,
                );
            }
        }
    }
    builder.finish()
}

/// The twist trail, one segment a sample, coloured the way the SO3 gizmo
/// colours its dial: red for positive twist, white for none, blue for
/// negative.
fn twist_trail(
    builder: &mut GeometryBuilder,
    twist: &TwistCurve,
    alpha: f32,
    style: &CurveStyle,
) {
    for (index, pair) in twist.points.windows(2).enumerate() {
        let angle = match (twist.angles.get(index), twist.angles.get(index + 1)) {
            (Some(from), Some(to)) => (from + to) * 0.5,
            _ => 0.0,
        };
        builder.segment(
            pair[0],
            pair[1],
            twist_color(angle).with_alpha(alpha * style.alpha),
            0,
            style.width,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_animation::{
        Curve, CurveNode, KeyMarkers, TimeComponent, TimeNode, TwistCurve,
    };
    use agent_editor::{Point, PointId, R3, SchemaId, VERTEX_STRIDE};
    use glam::{Mat4, Vec3};

    const VIEW: View = View {
        width: 64,
        height: 48,
        view_projection: [0.0; 16],
    };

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
                let base = shape * 6 * VERTEX_STRIDE;
                let floats = geometry.vertices[base..base + VERTEX_STRIDE]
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
        let geometry = lines(&[joint_curves()], &CurveStyle::default());
        assert_eq!(geometry.shape_count, 8);
        assert_eq!(geometry.vertex_count(), 48);
        assert_eq!(geometry.vertices.len(), 48 * VERTEX_STRIDE);
    }

    #[test]
    fn the_style_turns_components_and_markers_off() {
        let only_translation = CurveStyle {
            rotation: false,
            twist: false,
            markers: false,
            ..CurveStyle::default()
        };
        let geometry = lines(&[joint_curves()], &only_translation);
        assert_eq!(geometry.shape_count, 2);
        let no_markers = CurveStyle {
            markers: false,
            ..CurveStyle::default()
        };
        // The curves alone: two translation, one rotation, one twist.
        let geometry = lines(&[joint_curves()], &no_markers);
        assert_eq!(geometry.shape_count, 4);
        let cleared = CurveStyle {
            translation: false,
            rotation: false,
            twist: false,
            markers: false,
            ..CurveStyle::default()
        };
        assert_eq!(lines(&[joint_curves()], &cleared).shape_count, 0);
    }

    #[test]
    fn the_style_scales_alpha_and_width() {
        let style = CurveStyle {
            alpha: 0.5,
            width: 3.6,
            ..CurveStyle::default()
        };
        let geometry = lines(&[joint_curves()], &style);
        let first = segments(&geometry)
            .into_iter()
            .find(|(_, _, color)| *color == Color([0.15, 0.85, 0.9, 0.5]));
        assert!(first.is_some(), "the curve colour keeps its alpha times half");
        // Half the line width sits after position (3), colour (4), id (4),
        // other end (3); a segment is a quad expanded by its half width.
        let floats = geometry
            .vertices
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect::<Vec<_>>();
        assert_eq!(floats[14], 1.8);
    }

    #[test]
    fn a_remapped_curve_is_drawn_over_the_faint_one_it_was_read_from() {
        let mut curves = joint_curves();
        curves.remapped_translation = curve(&[[0.5, 0.0, 0.0], [1.5, 0.0, 0.0]]);
        let geometry = lines(&[curves], &CurveStyle::default());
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

    fn point_at(position: Vec3) -> Point {
        Point::new(
            PointId::new(1),
            SchemaId::new(1),
            R3::new(position),
            Vec::new(),
        )
    }

    /// The shapes that are point markers, as `(centre, colour)`.
    fn points(geometry: &Geometry) -> Vec<(Vec3, Color)> {
        segments(geometry)
            .into_iter()
            .filter(|(from, to, _)| *from == *to)
            .map(|(from, _, color)| (from, color))
            .collect()
    }

    #[test]
    fn the_key_points_and_time_nodes_get_handles() {
        let mut curves = joint_curves();
        let node = Vec3::new(1.0, 2.0, 3.0);
        let time_node = Vec3::new(0.5, 0.0, 0.0);
        curves.nodes = vec![CurveNode {
            time: 0.0,
            position: node,
            point: point_at(node),
        }];
        curves.time_nodes = vec![TimeNode {
            component: TimeComponent::Translation,
            index: 0,
            time: 0.0,
            parameter: 0.0,
            position: time_node,
            point: point_at(time_node),
        }];
        let with = lines(&[curves.clone()], &CurveStyle::default());
        let without = lines(
            &[curves],
            &CurveStyle {
                nodes: false,
                time_nodes: false,
                ..CurveStyle::default()
            },
        );
        // A key handle is a rim ring and a filled point (two shapes); a time
        // node is one ring.
        assert_eq!(with.shape_count, without.shape_count + 3);
        let drawn = points(&with);
        assert!(drawn.contains(&(node, KEY_NODE_COLOR)), "the key point handle");
        assert!(
            drawn.contains(&(time_node, TIME_NODE_COLOR)),
            "the time node ring"
        );
        // The dark rim is drawn around each node.
        assert!(drawn.contains(&(node, Color::new(0.02, 0.025, 0.04, 1.0))));
        // Off by request, neither node is drawn.
        let plain = points(&without);
        assert!(!plain.contains(&(node, KEY_NODE_COLOR)));
        assert!(!plain.contains(&(time_node, TIME_NODE_COLOR)));
    }

    #[test]
    fn the_node_handle_radius_and_alpha_follow_the_style() {
        let mut curves = joint_curves();
        curves.nodes = vec![CurveNode {
            time: 0.0,
            position: Vec3::ZERO,
            point: point_at(Vec3::ZERO),
        }];
        curves.rotation = Curve::default();
        curves.twist = TwistCurve::default();
        curves.markers.clear();
        let style = CurveStyle {
            translation: false,
            nodes: true,
            time_nodes: false,
            node_radius: 4.0,
            alpha: 0.5,
            ..CurveStyle::default()
        };
        let geometry = lines(&[curves], &style);
        // Rim ring and point, at the requested radius and alpha.
        let drawn = points(&geometry);
        let (_, color) = drawn
            .iter()
            .find(|(_, color)| color.0[3] == 0.5)
            .expect("the point carries the style's alpha");
        assert_eq!(color.0[..3], KEY_NODE_COLOR.0[..3]);
        // `size[0]` is each shape's radius: the rim ring's outer radius first
        // (node_radius + 1.5), then the point's own radius (one shape later).
        let floats = geometry
            .vertices
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect::<Vec<_>>();
        let shape = 6 * VERTEX_STRIDE / 4;
        assert_eq!(floats[14], 5.5);
        assert_eq!(floats[shape + 14], 4.0);
    }

    #[test]
    fn a_joint_off_screen_draws_nothing() {
        assert!(lines(&[], &CurveStyle::default()).is_empty());
        // A component held at one value is a single point, not a segment.
        let held = JointCurves {
            joint: 0,
            translation: curve(&[[1.0, 2.0, 3.0]]),
            ..JointCurves::default()
        };
        assert!(lines(&[held], &CurveStyle::default()).is_empty());
    }

    #[test]
    fn the_lines_are_uploaded_only_when_they_change() {
        let mut layer = CurveLines::new(4);
        layer.update(&[joint_curves()], &CurveStyle::default());
        let first = layer.layer_frame(VIEW);
        assert_eq!(first.buffers.len(), 2, "the shape and the camera");
        assert_eq!(first.textures.len(), 2);
        assert_eq!(layer.segment_count(), 8);

        // The same curves again: nothing to upload.
        layer.update(&[joint_curves()], &CurveStyle::default());
        let again = layer.layer_frame(VIEW);
        assert!(again.buffers.is_empty() && again.textures.is_empty());
        assert_eq!(layer.segment_count(), 8);

        // Another joint's curves, with no rotation keys.
        let mut other = joint_curves();
        other.translation = curve(&[[0.0, 0.0, 0.0], [0.0, 0.0, 5.0]]);
        other.markers.clear();
        other.twist = TwistCurve::default();
        layer.update(&[other], &CurveStyle::default());
        let changed = layer.layer_frame(VIEW);
        assert_eq!(changed.buffers.len(), 1, "only the shape");
        assert_eq!(layer.segment_count(), 2);

        // And off screen.
        layer.update(&[], &CurveStyle::default());
        assert_eq!(layer.segment_count(), 0);
        let cleared = layer.layer_frame(VIEW);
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
        layer.update(&[joint_curves()], &CurveStyle::default());
        let frame = layer.layer_frame(VIEW);
        assert!(frame.id_passes.is_empty(), "a curve has no group id");
        assert_eq!(frame.pick, None);
    }

    #[test]
    fn a_later_view_frame_only_carries_the_camera() {
        let mut layer = CurveLines::new(4);
        let mut resources = agent_renderer_core::Resources::default();
        layer.update(&[joint_curves()], &CurveStyle::default());
        let first = layer.layer_frame(VIEW);
        layer.apply(&first, &mut resources);
        let second = layer.layer_frame_for(64, 48, Mat4::IDENTITY);
        assert_eq!(second.buffers.len(), 1, "the camera uniform moved");
        assert!(second.textures.is_empty());
        layer.apply(&second, &mut resources);
        assert_eq!(resources.buffers().count(), 2);
        assert_eq!(resources.textures().count(), 2);
    }
}

//! The skeleton's own lines: one segment per joint, from its parent's world
//! position to its own.
//!
//! These used to be the R3 controllers' segments. Once a controller's data is
//! the joint's own offset from the rest pose (`docs/controller-frames.md`), the
//! segment says "how far this joint has moved", not "where the bone is" — so
//! the hierarchy is drawn here instead, from the scene the host already owns.
//! It gets its own layer and no id pass: bones are not pickable.

use agent_editor::{Color, Geometry, GeometryBuilder, LayerFrame, View, layer};
use agent_editor_host::LayerMount;
use agent_renderer::Resources;
use agent_usd::{SkeletonDef, SkeletonPose};
use glam::Vec3;

/// Bone lines read as scene, not as a handle: dim, thin, and behind the gizmos.
const BONE_COLOR: Color = Color::new(0.48, 0.54, 0.62, 1.0);
const BONE_WIDTH: f32 = 1.4;

pub struct BoneLines {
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

impl BoneLines {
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

    /// Rebuild the lines from one evaluated pose. Cheap enough (one segment per
    /// joint) to do whenever the pose changed rather than to diff.
    pub fn update(&mut self, skeleton: &SkeletonDef, pose: &SkeletonPose) {
        let positions = pose
            .world
            .iter()
            .map(|matrix| matrix.w_axis.truncate())
            .collect::<Vec<_>>();
        let geometry = lines(&skeleton.parents, &positions);
        self.shape_dirty |= geometry != self.geometry;
        self.geometry = geometry;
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
            buffers.push(agent_editor::BufferUpdate {
                buffer: layer::shape_buffer(self.namespace),
                revision: self.shape_revision,
                bytes: self.geometry.vertices.clone(),
            });
        }
        if view_changed {
            self.camera_revision = self.camera_revision.saturating_add(1);
            buffers.push(agent_editor::BufferUpdate {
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
                textures.push(agent_editor::TextureUpdate {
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

/// One segment per joint that has a parent: the hierarchy, drawn as the scene
/// sees it.
fn lines(parents: &[i32], positions: &[Vec3]) -> Geometry {
    let mut builder = GeometryBuilder::default();
    for (joint, parent) in parents.iter().enumerate() {
        let (Ok(parent), Some(to)) = (usize::try_from(*parent), positions.get(joint)) else {
            continue;
        };
        let Some(from) = positions.get(parent) else {
            continue;
        };
        builder.segment(*from, *to, BONE_COLOR, 0, BONE_WIDTH);
    }
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_draws_nothing_and_every_other_joint_draws_one_bone() {
        let parents = [-1, 0, 1, 1];
        let positions = [
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(1.0, 0.0, 3.0),
        ];
        let geometry = lines(&parents, &positions);
        // Three joints have a parent, so three segments of six vertices each.
        assert_eq!(geometry.shape_count, 3);
        assert_eq!(geometry.vertex_count(), 18);
        assert_eq!(geometry.vertices.len(), 18 * agent_editor::VERTEX_STRIDE);
    }

    #[test]
    fn a_parent_that_is_not_a_joint_is_skipped_rather_than_guessed() {
        let parents = [-1, 7];
        let positions = [Vec3::ZERO, Vec3::X];
        assert_eq!(lines(&parents, &positions).shape_count, 0);
    }
}

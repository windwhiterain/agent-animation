//! A geometry layer over the rendered frame.
//!
//! One editor layer: a vertex buffer of quad shapes from
//! [`agent_editor::GeometryBuilder`], the camera uniform it projects with, and
//! the depth and ID textures its passes use. Buffers go out only when their
//! contents changed, and the mount applies what did to an `agent-renderer`
//! resource set.
//!
//! The overlay layers of this crate — the skeleton's [`crate::BoneLines`] and
//! its [`crate::CurveLines`] — are each one of these with their own namespace
//! and geometry, so the interactive viewport and the daemon's offscreen stills
//! and clips draw them through the same code.

use std::collections::BTreeMap;

use agent_editor::layer;
use agent_editor::protocol::LayerFrame;
use agent_editor::{BufferUpdate, Geometry, TextureUpdate, View};
use agent_renderer_core::{BufferId, Resources, TextureId};

pub(crate) struct ShapeLayer {
    namespace: u32,
    frame: u64,
    shape_revision: u64,
    camera_revision: u64,
    texture_revision: u64,
    geometry: Geometry,
    /// Set when the shape geometry differs from what the last frame carried.
    shape_dirty: bool,
    last_view: Option<View>,
    last_size: Option<(u32, u32)>,
    /// The layer's pipelines and resources as already mounted.
    pipelines_applied: bool,
    buffers: BTreeMap<BufferId, u64>,
    textures: BTreeMap<TextureId, u64>,
}

impl ShapeLayer {
    pub fn new(namespace: u32) -> Self {
        Self {
            namespace,
            frame: 0,
            shape_revision: 0,
            camera_revision: 0,
            texture_revision: 0,
            geometry: Geometry::default(),
            shape_dirty: true,
            last_view: None,
            last_size: None,
            pipelines_applied: false,
            buffers: BTreeMap::new(),
            textures: BTreeMap::new(),
        }
    }

    pub fn geometry(&self) -> &Geometry {
        &self.geometry
    }

    /// Replace the layer's shapes; only a different geometry is re-uploaded.
    pub fn set_geometry(&mut self, geometry: Geometry) {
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

    /// [`ShapeLayer::layer_frame`] for a caller holding a plain view-projection
    /// matrix rather than an `agent-editor` [`View`].
    pub fn layer_frame_for(
        &mut self,
        width: u32,
        height: u32,
        view_projection: glam::Mat4,
    ) -> LayerFrame {
        let view = View {
            width,
            height,
            view_projection: view_projection.to_cols_array(),
        };
        self.layer_frame(view)
    }

    /// Mount this frame's changed resources into the renderer's resource set.
    pub fn apply(&mut self, frame: &LayerFrame, resources: &mut Resources) {
        let program = layer::program(self.namespace);
        if !self.pipelines_applied {
            for (id, pipeline) in &program.pipelines {
                resources.insert_pipeline(*id, pipeline.clone());
            }
            self.pipelines_applied = true;
        }
        for update in &frame.buffers {
            if self.buffers.get(&update.buffer) == Some(&update.revision) {
                continue;
            }
            let usage = program
                .buffers
                .iter()
                .find_map(|(id, usage)| (*id == update.buffer).then_some(*usage))
                .expect("frame references a buffer absent from its layer program");
            // A buffer that is already registered with the same usage and length
            // is the same GPU buffer: rewrite its contents instead of replacing
            // its identity, so the backend uploads bytes into the buffer it
            // holds and every bind point naming it stays valid.
            let rewritten = resources.buffer(update.buffer).is_ok_and(|existing| {
                existing.usage == usage && existing.bytes.len() == update.bytes.len()
            }) && resources.write_buffer(update.buffer, &update.bytes).is_ok();
            if !rewritten {
                resources.insert_buffer(update.buffer, update.bytes.clone(), usage);
            }
            self.buffers.insert(update.buffer, update.revision);
        }
        for update in &frame.textures {
            if self.textures.get(&update.texture) == Some(&update.revision) {
                continue;
            }
            let (format, usage) = program
                .textures
                .iter()
                .find_map(|(id, format, usage)| {
                    (*id == update.texture).then_some((*format, *usage))
                })
                .expect("frame references a texture absent from its layer program");
            resources.insert_texture(update.texture, update.width, update.height, format, usage);
            self.textures.insert(update.texture, update.revision);
        }
    }
}

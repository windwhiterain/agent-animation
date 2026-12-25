//! The camera bone as a camera: turning a bone's world transform into a view,
//! and editing it through the same [`Character`] machinery as every other
//! bone.
//!
//! A camera bone is a one-joint skeleton (see [`agent_usd::camera`]). Its world
//! transform *is* the camera's place in the world: the bone's local frame is
//! the camera's own — `+X` right, `+Y` up, `-Z` the direction it looks — so the
//! view matrix is just the inverse of that world transform, and a perspective
//! projection composed with it is what the renderer draws through. Because the
//! camera is a bone, every tool that edits a bone edits it: its switch shows
//! its {T, R} curves, a key point drag writes a USD key, its time curves retime
//! it, and an animation graph can move and turn it.
//!
//! [`Character::camera_world`] evaluates the camera bone at the current time
//! through its own time curves whether or not it is the skeleton being edited,
//! so a shot plays back while the character's bones are the ones on screen.

use agent_usd::{ComponentTimes, JointPose};
use glam::{Mat4, Vec3};

use crate::{AnimationError, Character};

/// The view matrix a camera bone's world transform stands for.
///
/// The bone's frame is the camera's: `+X` right, `+Y` up, `-Z` forward, the
/// convention a right-handed perspective projection expects. The view is the
/// inverse of the world transform — the matrix that carries the world into
/// that frame. A camera bone is rigid (scale 1), so the inverse is exact; a
/// singular transform falls back to the identity rather than poisoning a frame.
pub fn view(world: Mat4) -> Mat4 {
    if world.determinant().abs() <= 1.0e-12 {
        return Mat4::IDENTITY;
    }
    world.inverse()
}

/// A perspective projection through a camera bone's world transform.
pub fn view_projection(world: Mat4, fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let projection = Mat4::perspective_rh(fov_y, aspect.max(1.0e-3), near, far.max(near * 2.0));
    projection * view(world)
}

/// The camera bone world transform that looks from `eye` toward `target` with
/// `up` — the inverse of [`view`], for seeding a camera bone from a viewport.
///
/// The columns are the camera's right, up and backward axes and its eye: the
/// frame whose inverse is `look_at_rh(eye, target, up)`.
pub fn world_from_look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let forward = (target - eye).normalize_or_zero();
    let right = forward.cross(up).normalize_or_zero();
    let cam_up = right.cross(forward);
    Mat4::from_cols(
        right.extend(0.0),
        cam_up.extend(0.0),
        (-forward).extend(0.0),
        eye.extend(1.0),
    )
}

impl Character {
    /// The index of the camera bone's skeleton, if the asset has one.
    pub fn camera_bone(&self) -> Option<usize> {
        agent_usd::camera::find(&self.scene)
    }

    /// Whether the skeleton being edited is the camera bone.
    pub fn editing_camera(&self) -> bool {
        self.camera_bone().is_some() && self.camera_bone() == self.skeleton
    }

    /// The camera bone's world transform at the current time, read through its
    /// own time curves — whether or not it is the skeleton being edited.
    pub fn camera_world(&self) -> Option<Mat4> {
        let camera = self.camera_bone()?;
        let pose = self
            .scene
            .evaluate_with(camera, self.time, &self.remap_for(camera));
        pose.world.first().copied()
    }

    /// The view matrix the camera bone gives at the current time.
    pub fn camera_view(&self) -> Option<Mat4> {
        self.camera_world().map(view)
    }

    /// A perspective projection through the camera bone at the current time.
    pub fn camera_view_projection(&self, fov_y: f32, aspect: f32, near: f32, far: f32) -> Option<Mat4> {
        self.camera_world()
            .map(|world| view_projection(world, fov_y, aspect, near, far))
    }

    /// Select the camera bone for editing, the way a character's skeleton is
    /// selected: its joints become the editor's, its clip the active one.
    /// Answers whether there was a camera bone to select.
    pub fn select_camera_bone(&mut self) -> bool {
        let Some(camera) = self.camera_bone() else {
            return false;
        };
        let path = self.scene.skeletons[camera].path.clone();
        self.select_skeleton(Some(path));
        true
    }

    /// Author a camera bone into the asset from a world transform, keyed across
    /// the stretch the active clip plays, and select it for editing.
    ///
    /// Pending edits are saved first so the re-import the creation does cannot
    /// lose them. The bone starts as a still shot at `world`; its keys are then
    /// edited like any other bone's, or driven by an animation graph.
    pub fn add_camera_bone(&mut self, world: Mat4) -> Result<(), AnimationError> {
        if self.camera_bone().is_some() {
            return Ok(());
        }
        self.save()?;
        let pose = JointPose::from_matrix(world);
        let times = match self.clip.as_deref().and_then(|path| {
            self.scene
                .clips
                .iter()
                .find(|clip| clip.path == path)
                .and_then(|clip| clip.playback_range())
        }) {
            Some((start, end)) if end > start => vec![start, end],
            _ => vec![0.0],
        };
        agent_usd::camera::create(&self.stage, &mut self.scene, "/CameraRig", pose, &times)?;
        // Creation re-imported the scene; the selection it left is the first
        // skeleton, so point the editor back at the character before selecting
        // the camera bone, which rebuilds its curves.
        self.select_camera_bone();
        Ok(())
    }

    /// The time each component of a skeleton's joints is read at, through that
    /// skeleton's own clip's time curves. Like [`Character::remap`], but for a
    /// skeleton that is not the one being edited — the camera bone plays its
    /// remap while the character's bones are on screen.
    pub(crate) fn remap_for(&self, skeleton: usize) -> impl Fn(usize, f64) -> ComponentTimes + '_ {
        let definition = self.scene.skeletons.get(skeleton);
        let clip = self
            .scene
            .clip_maps
            .get(skeleton)
            .and_then(|map| map.as_ref())
            .map(|map| self.scene.clips[map.clip].path.as_str());
        move |joint, time| {
            let name = definition.and_then(|definition| definition.joints.get(joint));
            let curves = name.and_then(|name| {
                clip.and_then(|clip| self.time_curves.get(clip))
                    .and_then(|table| table.get(name))
            });
            match curves {
                Some(curves) => ComponentTimes {
                    translation: curves.translation.at(time),
                    rotation: curves.rotation.at(time),
                    scale: time,
                },
                None => ComponentTimes::same(time),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The view a camera bone gives is the inverse of its world transform, and
    /// composing the two leaves a point where it was.
    #[test]
    fn the_view_is_the_inverse_of_the_camera_world() {
        let world = world_from_look_at(Vec3::new(3.0, 4.0, 5.0), Vec3::ZERO, Vec3::Z);
        let view = view(world);
        let round_trip = view * world;
        let close = |a: Mat4, b: Mat4| {
            a.to_cols_array()
                .iter()
                .zip(b.to_cols_array())
                .all(|(a, b)| (a - b).abs() < 1.0e-4)
        };
        assert!(close(round_trip, Mat4::IDENTITY), "{round_trip:?}");
        // The eye maps to the origin of view space.
        let eye = view.transform_point3(Vec3::new(3.0, 4.0, 5.0));
        assert!(eye.length() < 1.0e-5, "{eye:?}");
        // The target sits down the view's -Z.
        let target = view.transform_point3(Vec3::ZERO);
        assert!(target.z < 0.0 && target.x.abs() < 1.0e-5 && target.y.abs() < 1.0e-5, "{target:?}");
    }

    /// A character can grow a camera bone, look through it, edit it as the
    /// selected skeleton, and keep it across a save and reopen.
    #[test]
    fn a_character_grows_and_keeps_a_camera_bone() {
        let directory = std::env::temp_dir().join(format!(
            "agent-animation-camera-{}", std::process::id()
        ));
        std::fs::create_dir_all(&directory).expect("temp directory");
        let asset = directory.join("skin_character.usda");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/skin_character.usda");
        std::fs::copy(&source, &asset).expect("copy the asset");

        let mut character = Character::open(&asset).expect("open");
        assert!(character.camera_bone().is_none());
        let eye = Vec3::new(4.0, -6.0, 3.0);
        let target = Vec3::new(0.0, 0.0, 1.0);
        let world = world_from_look_at(eye, target, Vec3::Z);
        character.set_time(5.0);
        character.add_camera_bone(world).expect("add camera bone");

        // The camera bone is now the skeleton being edited, and looking through
        // it gives the view it was seeded with.
        assert!(character.editing_camera());
        let got = character.camera_world().expect("camera world");
        assert!(
            got.to_cols_array().iter().zip(world.to_cols_array())
                .all(|(a, b)| (a - b).abs() < 1.0e-3),
            "{got:?} against {world:?}"
        );
        let vp = character.camera_view_projection(0.7, 1.3, 0.05, 200.0).expect("view");
        assert!(vp.is_finite());

        // Saving and reopening keeps the camera bone and its shot.
        character.save().expect("save");
        let reopened = Character::open(&asset).expect("reopen");
        assert!(reopened.camera_bone().is_some());
        let got = reopened.camera_world().expect("camera world after reopen");
        assert!(
            got.to_cols_array().iter().zip(world.to_cols_array())
                .all(|(a, b)| (a - b).abs() < 1.0e-3),
            "{got:?}"
        );

        std::fs::remove_dir_all(&directory).ok();
    }

    /// A camera bone seeded from a look-at looks where the look-at looked: the
    /// view it gives matches `look_at_rh` directly.
    #[test]
    fn a_seeded_camera_matches_a_look_at() {
        let eye = Vec3::new(2.0, -3.0, 4.0);
        let target = Vec3::new(0.0, 0.0, 1.0);
        let world = world_from_look_at(eye, target, Vec3::Z);
        let expected = Mat4::look_at_rh(eye, target, Vec3::Z);
        let got = view(world);
        assert!(
            got.to_cols_array()
                .iter()
                .zip(expected.to_cols_array())
                .all(|(a, b)| (a - b).abs() < 1.0e-4),
            "{got:?} against {expected:?}"
        );
    }
}

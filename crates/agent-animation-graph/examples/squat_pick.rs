//! Author a "squat down and pick something up" clip into a copy of an asset,
//! as an animation graph.
//!
//! ```text
//! cargo run -p agent-animation-graph --example squat_pick -- [source.usdc] [output.usdc] [--json]
//! ```
//!
//! The source is copied and never written to. In the copy the clip's keys from
//! `FIRST` to `LAST` are replaced by full-body keys a graph solves: the hips
//! descend and the torso leans, the legs are solved so the feet stay planted on
//! the balls of the feet, the right arm reaches a point on the ground, the
//! fingers close, and the body comes back up. The stage's time range is set to
//! the new keys, so the copy plays them.
//!
//! The motion starts from the pose the asset holds at the first key of its clip
//! — a relaxed stand — and everything below is that choreography written as
//! nodes: where the feet stand and how far they point, how low the hips go, how
//! far the hand reaches. The solving, the keys and the report are the graph's;
//! `--json` prints the same graph for `run_graph`.
//!
//! How the rig stands is read from the asset: which way the hips face, how high
//! the ankles are above the lowest skinned point, how long the legs are, and the
//! world orientation a flat foot lies in.
//!
//! The order of the nodes is part of the choreography: the feet are planted
//! before the body moves, so the handle each foot hands on carries the world
//! orientation the foot is to keep, and the leg is solved to that handle once
//! the hips have gone down.

use agent_animation::MainAxes;
use agent_animation_graph::{
    AnchorConfig, Animation, AxisConfig, BlendConfig, GraphConfig, Measure, MixClipConfig,
    NodeConfig, OrientationConfig, PoleConfig, Rig, Times, Track, animated_skeleton, bake, ground,
    measure,
};
use agent_usd::{CharacterScene, SkeletonDef, Stage};
use glam::{Mat3, Quat, Vec3};

/// The first and last time code of the authored clip.
const FIRST: f64 = 101.0;
const LAST: f64 = 173.0;

// When things happen, in time codes.
const DESCEND: (f64, f64) = (105.0, 131.0);
const REACH: (f64, f64) = (117.0, 133.0);
const GRASP: (f64, f64) = (129.0, 137.0);
const RISE: (f64, f64) = (143.0, 167.0);
const ARM_HOME: (f64, f64) = (143.0, 161.0);

// How far things go.
const STANCE_WIDTH: f32 = 21.0;
const TOE_OUT: f32 = degrees(14.0);
const HIPS_DROP: f32 = 44.0;
const HIPS_BACK: f32 = 9.0;
const HIPS_PITCH: f32 = degrees(24.0);
const SPINE_PITCH: [f32; 3] = [degrees(14.0), degrees(12.0), degrees(10.0)];
const NECK_PITCH: f32 = degrees(5.0);
const HEAD_PITCH: f32 = degrees(10.0);
const HEEL_LIFT: f32 = degrees(26.0);
const ARM_BACK: f32 = degrees(25.0);
/// How far the reaching shoulder's girdle goes forward and down with the arm.
const SHOULDER_FORWARD: f32 = degrees(25.0);
const SHOULDER_DOWN: f32 = degrees(12.0);
const FINGER_CURL: [f32; 3] = [degrees(50.0), degrees(60.0), degrees(40.0)];
/// How far ahead of the hip joints the ankles sit.
const ANKLE_AHEAD: f32 = 0.0;
/// Where the object lies: ahead of the stance centre, inside the right foot.
const OBJECT_AHEAD: f32 = 21.0;
const OBJECT_INSIDE: f32 = 4.0;
const OBJECT_HEIGHT: f32 = 4.0;
/// The wrist that puts the fingers on the object: above it and behind it.
const HAND_RISE: f32 = 8.0;
const HAND_BACK: f32 = 3.0;

const LEFT: usize = 0;
const RIGHT: usize = 1;

const fn degrees(angle: f32) -> f32 {
    angle * std::f32::consts::PI / 180.0
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args()
        .skip(1)
        .filter(|argument| argument != "--json");
    let json = std::env::args()
        .skip(1)
        .any(|argument| argument == "--json");
    let source = arguments
        .next()
        .unwrap_or_else(|| "examples/HumanFemale.walk.usdc".to_owned());
    let output = arguments
        .next()
        .unwrap_or_else(|| "examples/HumanFemale.squat_pick.usdc".to_owned());

    // The stance is read from the source, which is never written to.
    let stage = Stage::open(&source)?;
    let scene = CharacterScene::import(&stage)?;
    let skeleton = animated_skeleton(&scene).ok_or("the asset has no animated skeleton")?;
    let definition = &scene.skeletons[skeleton];
    let stand = Stand::new(definition, &scene, skeleton);
    let config = graph(&stand, &source);
    if json {
        println!("{}", config.to_json()?);
        return Ok(());
    }
    println!(
        "character faces ({:.3}, {:.3}): a right-side view is --yaw {:.3}, a front view --yaw {:.3}",
        stand.frame.forward.x,
        stand.frame.forward.y,
        (-stand.frame.left.x).atan2(-stand.frame.left.y),
        stand.frame.forward.x.atan2(stand.frame.forward.y),
    );

    std::fs::copy(&source, &output)?;
    if let Some(sidecar) = MainAxes::beside(&source) {
        std::fs::copy(&sidecar, MainAxes::sidecar(&output))?;
    }
    let stage = Stage::open(&output)?;
    let mut scene = CharacterScene::import(&stage)?;
    let stack = config.build()?.compose()?;
    let summary = stack.animation().curve_summary();
    println!(
        "curves after graph (step 1): {} sampled uniformly on the operation grid, {} still sparse authored",
        summary.sampled, summary.authored
    );
    let report = bake(&mut scene, &stage, skeleton, stack.rig(), stack.animation())?;
    stage.set_time_range(FIRST, LAST)?;
    scene.save(&stage)?;
    println!(
        "authored {} keys at {} times into {output}; the stage plays {FIRST}..{LAST}",
        report.keys, report.times
    );
    for joint in &report.skipped {
        println!("  the clip does not list {joint}, so its keys were not written");
    }
    let handles = stack.controllers();
    for (name, _) in handles.iter() {
        let at = |time: f64| {
            handles
                .at(name, time)
                .and_then(agent_animation_graph::world_position)
                .map(|point| format!("({:.2}, {:.2}, {:.2})", point.x, point.y, point.z))
                .unwrap_or_else(|| "no position".to_owned())
        };
        println!(
            "  handle {name}: {} at the bottom of the squat, {} at the last time",
            at(DESCEND.1),
            at(LAST)
        );
    }

    report_motion(&output, &stand)?;
    Ok(())
}

/// How the character stands and where it reaches: everything the graph's
/// configuration needs that has to be read from the asset.
struct Stand {
    frame: Frame,
    /// Where each ankle is planted, and the world orientation each foot lies
    /// in once it is turned out.
    ankle: [Vec3; 2],
    foot: [Mat3; 2],
    /// The way each foot points, and its own left.
    heading: [Vec3; 2],
    lateral: [Vec3; 2],
    /// Where the hips stand over the planted feet.
    hips: Vec3,
    /// Where the object lies, and the wrist that puts the fingers on it.
    object: Vec3,
    wrist: Vec3,
    /// Which way the reaching elbow is pushed.
    pole: Vec3,
}

/// The character in the world: which way it faces, where the ground is, and
/// where the middle of its stance sits.
struct Frame {
    forward: Vec3,
    left: Vec3,
    ground: f32,
    center: Vec3,
}

impl Stand {
    fn new(definition: &SkeletonDef, scene: &CharacterScene, skeleton: usize) -> Self {
        let joint = |name: &str| {
            definition
                .joint_index(name)
                .unwrap_or_else(|| panic!("the skeleton has no joint {name}"))
        };
        // The pose the motion starts from: the asset's own first key.
        let base = scene.evaluate(skeleton, 0.0);
        let position = |name: &str| base.world[joint(name)].w_axis.truncate();
        let direction = |name: &str, axis: Vec3| {
            (Mat3::from_mat4(base.world[joint(name)]) * axis).normalize_or_zero()
        };
        let frame = Frame {
            forward: horizontal(-direction("Hips", Vec3::Y)),
            left: horizontal(direction("Hips", Vec3::X)),
            ground: ground(scene, skeleton, 0.0),
            center: Vec3::ZERO,
        };
        let middle = (position("LLeg") + position("RLeg")) * 0.5;
        let frame = Frame {
            center: Vec3::new(middle.x, middle.y, frame.ground),
            ..frame
        };

        // The feet stand a stance width apart, each turned out a little from
        // the way the character faces.
        let ankle_height = position("LFoot").z - frame.ground;
        let ankle = [LEFT, RIGHT].map(|side| {
            let across = if side == LEFT { 1.0 } else { -1.0 };
            let point = frame.center
                + frame.left * (STANCE_WIDTH * 0.5 * across)
                + frame.forward * ANKLE_AHEAD;
            Vec3::new(point.x, point.y, frame.ground + ankle_height)
        });
        let (sin, cos) = TOE_OUT.sin_cos();
        let heading = [
            frame.forward * cos + frame.left * sin,
            frame.forward * cos - frame.left * sin,
        ];
        let lateral = [
            frame.left * cos - frame.forward * sin,
            frame.left * cos + frame.forward * sin,
        ];
        // How far the left foot is turned from where it stood. The left foot
        // lies as it does in the stand, turned to point where it should; the
        // right one is its mirror image across the character's sagittal plane.
        let standing = horizontal(direction("LFoot", Vec3::Y));
        let turn = standing.angle_between(heading[LEFT]) * standing.cross(heading[LEFT]).z.signum();
        let left_foot = Mat3::from_quat(Quat::from_axis_angle(Vec3::Z, turn))
            * Mat3::from_mat4(base.world[joint("LFoot")]);
        let foot = [left_foot, mirrored(left_foot, frame.left)];

        // The hips stand where the shorter leg is all but straight.
        let leg = |side: &str| {
            let knee = definition
                .joint_index(&format!("{side}Knee"))
                .expect("a knee");
            let foot = definition
                .joint_index(&format!("{side}Foot"))
                .expect("a foot");
            vec3(base.local[knee].translation).length()
                + vec3(base.local[foot].translation).length()
        };
        let reach = leg("L").min(leg("R")) * 0.995;
        let hips = position("Hips");
        let hip_joint = position("RLeg");
        let planted = ankle[RIGHT];
        let flat = Vec3::new(hip_joint.x - planted.x, hip_joint.y - planted.y, 0.0).length();
        let height = planted.z + (reach * reach - flat * flat).max(0.0).sqrt();
        let hips = Vec3::new(hips.x, hips.y, height - (hip_joint.z - hips.z));

        let object = frame.center + frame.forward * OBJECT_AHEAD
            - frame.left * (STANCE_WIDTH * 0.5 - OBJECT_INSIDE)
            + Vec3::Z * OBJECT_HEIGHT;
        let wrist = object + Vec3::Z * HAND_RISE - frame.forward * HAND_BACK;
        let pole = (-frame.forward * 0.75 - frame.left * 0.6).normalize();
        Self {
            frame,
            ankle,
            foot,
            heading,
            lateral,
            hips,
            object,
            wrist,
            pole,
        }
    }
}

/// The squat as a graph: one node per thing the motion does.

macro_rules! push_chain {
    ($nodes:ident, $variant:ident { $($field:tt)* }) => {{
        let input = $nodes
            .last()
            .map(|node: &NodeConfig| node.id().to_owned())
            .unwrap_or_else(|| "char".to_owned());
        let id = format!("n{}", $nodes.len());
        $nodes.push(NodeConfig::$variant {
            id,
            input,
            $($field)*
        });
    }};
}

fn graph(stand: &Stand, source: &str) -> GraphConfig {
    let frame = &stand.frame;
    // How far along each part of the motion a time code is, as tracks: 0
    // standing, 1 at the bottom of the squat; 0 with the arm at the side, 1
    // with the hand on the object; 0 with the fingers open, 1 closed.
    let mut nodes = vec![NodeConfig::Freeze {
        id: "freeze".to_owned(),
        input: "char".to_owned(),
        at: 0.0,
    }]; // The feet are planted before the body moves. A node turns a joint from
    // where it is, so a foot's handle carries the world orientation the foot is
    // to keep only while nothing above it has moved yet; the leg is solved to
    // that handle once the hips have gone down.
    for (side, name) in [(LEFT, "L"), (RIGHT, "R")] {
        let foot = format!("{name}Foot");
        let handle = format!("foot.{name}");
        push_chain!(
            nodes,
            Move {
                joint: foot.clone(),
                to: Some(stand.ankle[side].to_array()),
                by: None,
                emit: Some(handle.clone()),
            }
        );
        push_chain!(
            nodes,
            Pin {
                joint: foot.clone(),
                position: None,
                orientation: Some(OrientationConfig::World(columns(stand.foot[side]))),
                emit: Some(handle.clone()),
            }
        );
        push_chain!(
            nodes,
            Pivot {
                joint: foot,
                about: AnchorConfig::Joint(format!("{name}Toes")),
                axis: stand.lateral[side].to_array(),
                angle: squat_scaled(HEEL_LIFT),
                emit: Some(handle),
            }
        );
    }
    // The hips go down and back, and pitch; a world-space pitch then turns the
    // spine and the head as a whole, each joint from where its parent left it.
    push_chain!(
        nodes,
        Move {
            joint: "Hips".to_owned(),
            to: Some(stand.hips.to_array()),
            by: Some(Track::through([
                (DESCEND.0, [0.0; 3]),
                (DESCEND.1, drop(stand).to_array()),
                (RISE.0, drop(stand).to_array()),
                (RISE.1, [0.0; 3]),
            ])),
            emit: Some("hips".to_owned()),
        }
    );
    push_chain!(
        nodes,
        Turn {
            joint: "Hips".to_owned(),
            axis: AxisConfig::World(frame.left.to_array()),
            angle: squat_scaled(HIPS_PITCH),
            emit: None,
        }
    );
    for (joint, pitch) in [
        ("Torso", SPINE_PITCH[0]),
        ("Chest", SPINE_PITCH[1]),
        ("UpChest", SPINE_PITCH[2]),
        ("Neck", NECK_PITCH),
        ("Head", HEAD_PITCH),
    ] {
        push_chain!(
            nodes,
            Turn {
                joint: joint.to_owned(),
                axis: AxisConfig::World(frame.left.to_array()),
                angle: squat_scaled(pitch),
                emit: None,
            }
        );
    }
    // Each leg is solved to wherever the planted foot left its handle, and the
    // foot is pinned back there with the orientation the handle carries.
    for (side, name) in [(LEFT, "L"), (RIGHT, "R")] {
        let foot = format!("{name}Foot");
        let handle = format!("foot.{name}");
        push_chain!(
            nodes,
            Ik2Bone {
                root: format!("{name}Leg"),
                middle: format!("{name}Knee"),
                end: foot.clone(),
                target: AnchorConfig::Controller(handle.clone()),
                pole: PoleConfig::Direction(stand.heading[side].to_array()),
                orientation: None,
                emit: Some(format!("ankle.{name}")),
            }
        );
        push_chain!(
            nodes,
            Pin {
                joint: foot,
                position: Some(AnchorConfig::Controller(handle.clone())),
                orientation: Some(OrientationConfig::Controller(handle)),
                emit: None,
            }
        );
        // The toes stay flat on the ground while the foot lifts its heel.
        push_chain!(
            nodes,
            Pin {
                joint: format!("{name}Toes"),
                position: None,
                orientation: Some(OrientationConfig::Reference),
                emit: None,
            }
        );
    }
    // The shoulder girdle goes with the reaching arm: forward and down.
    for (axis, angle) in [(frame.forward, SHOULDER_DOWN), (Vec3::Z, SHOULDER_FORWARD)] {
        push_chain!(
            nodes,
            Turn {
                joint: "RShldr".to_owned(),
                axis: AxisConfig::World(axis.to_array()),
                angle: scaled(REACH, ARM_HOME, angle),
                emit: None,
            }
        );
    }
    // The free arm hangs by its own weight rather than with the chest, and
    // swings a little behind for balance.
    let hang = (-Vec3::Z - frame.forward * ARM_BACK.tan()).normalize();
    push_chain!(
        nodes,
        Aim {
            joint: "LArm".to_owned(),
            direction: Track::through([
                (DESCEND.0, (-Vec3::Z).to_array()),
                (DESCEND.1, hang.to_array()),
                (RISE.0, hang.to_array()),
                (RISE.1, (-Vec3::Z).to_array()),
            ]),
            emit: None,
        }
    );
    // The reaching arm is solved toward a wrist target. That branch is cut
    // into the timeline over the reach — the editor's transition is what
    // fades an arm in and out, not a weight on the solve.
    let arm_base = nodes
        .last()
        .map(|node| node.id().to_owned())
        .expect("the chain has nodes");
    push_chain!(
        nodes,
        Ik2Bone {
            root: "RArm".to_owned(),
            middle: "RElbow".to_owned(),
            end: "RHand".to_owned(),
            target: AnchorConfig::Point(stand.wrist.to_array()),
            pole: PoleConfig::Direction(stand.pole.to_array()),
            orientation: None,
            emit: Some("wrist.R".to_owned()),
        }
    );
    // The fingers curl toward the palm, about the joint's own X.
    for (index, joint) in [
        "RIndex",
        "RIndexMid",
        "RIndexTip",
        "RMiddle",
        "RMiddleMid",
        "RMiddleTip",
        "RRing",
        "RRingMid",
        "RRingTip",
        "RPinky",
        "RPinkyMid",
        "RPinkyTip",
    ]
    .iter()
    .enumerate()
    {
        push_chain!(
            nodes,
            Turn {
                joint: (*joint).to_owned(),
                axis: AxisConfig::Local(Vec3::X.to_array()),
                angle: Track::through([(GRASP.0, 0.0), (GRASP.1, FINGER_CURL[index % 3])]),
                emit: None,
            }
        );
    }
    // The arm that reaches is a branch of its own, cut into the timeline: in
    // over the reach, out again as the hand comes home to the side. Nothing on
    // the solve carries a fade — the editor's transition window does.
    let arm_with = nodes
        .last()
        .map(|node| node.id().to_owned())
        .expect("the chain has nodes");
    nodes.push(NodeConfig::Mix {
        id: format!("n{}", nodes.len()),
        inputs: vec![arm_base.clone(), arm_with.clone()],
        clips: vec![
            // The standing clip, from the first time to the reach: the mix's
            // clip is what its cuts cover, so the base lays the clock down.
            MixClipConfig {
                input: arm_base.clone(),
                from: Some(FIRST),
                to: Some(REACH.0),
                at: Some(FIRST),
                stretch: None,
                duration: None,
                blend: None,
            },
            MixClipConfig {
                input: arm_with,
                from: Some(REACH.0),
                to: Some(ARM_HOME.1),
                at: Some(REACH.0),
                stretch: None,
                duration: None,
                blend: Some(BlendConfig::Window([REACH.0, REACH.1])),
            },
            MixClipConfig {
                input: arm_base,
                from: Some(ARM_HOME.1),
                to: None,
                at: Some(ARM_HOME.1),
                stretch: None,
                duration: None,
                blend: Some(BlendConfig::Window([ARM_HOME.0, ARM_HOME.1])),
            },
        ],
    });
    let mut with_import = vec![NodeConfig::Import {
        id: "char".to_owned(),
        asset: source.to_owned(),
        skeleton: None,
    }];
    with_import.extend(nodes);
    GraphConfig {
        times: Times {
            start: Some(FIRST),
            end: Some(LAST),
            step: Some(1.0),
        },
        nodes: with_import,
    }
}

/// How far the hips go at the bottom of the squat: down, and back.
fn drop(stand: &Stand) -> Vec3 {
    -Vec3::Z * HIPS_DROP - stand.frame.forward * HIPS_BACK
}

/// A track that rises from 0 to `value` across `rise` and falls back across
/// `fall`, smoothstep both ways and held outside.
fn scaled(rise: (f64, f64), fall: (f64, f64), value: f32) -> Track<f32> {
    Track::through([
        (rise.0, 0.0),
        (rise.1, value),
        (fall.0, value),
        (fall.1, 0.0),
    ])
}

/// The same track for something that follows the squat.
fn squat_scaled(value: f32) -> Track<f32> {
    scaled(DESCEND, RISE, value)
}

/// Read the authored file back and say what it does: how low the hips go, how
/// far the knees bend, whether the balls of the feet stay where they were put,
/// and how close the fingertips come to the object.
fn report_motion(path: &str, stand: &Stand) -> Result<(), Box<dyn std::error::Error>> {
    let stage = Stage::open(path)?;
    let scene = CharacterScene::import(&stage)?;
    let skeleton = animated_skeleton(&scene).ok_or("the asset has no animated skeleton")?;
    let axes = match MainAxes::beside(path) {
        Some(sidecar) => MainAxes::load(&sidecar)?,
        None => MainAxes::default(),
    };
    let rig = Rig::new(scene.skeletons[skeleton].clone(), axes);
    let animation = Animation::of(&scene, skeleton);
    let ground = stand.frame.ground;
    // The balls of the feet are where the toes are at the first time of the
    // clip; slip is how far they are from there later.
    let ball = ["LToes", "RToes"].map(|toes| {
        animation.pose(&rig, FIRST).world[rig.joint(toes).expect("toes")]
            .w_axis
            .truncate()
    });
    let measures = [
        Measure::Height {
            joint: "Hips".to_owned(),
            ground,
        },
        Measure::Angle {
            a: "LLeg".to_owned(),
            b: "LKnee".to_owned(),
            c: "LFoot".to_owned(),
        },
        Measure::Angle {
            a: "RLeg".to_owned(),
            b: "RKnee".to_owned(),
            c: "RFoot".to_owned(),
        },
        Measure::Height {
            joint: "RIndexEnd".to_owned(),
            ground,
        },
        Measure::Distance {
            joint: "LToes".to_owned(),
            to: ball[LEFT].to_array(),
        },
        Measure::Distance {
            joint: "RToes".to_owned(),
            to: ball[RIGHT].to_array(),
        },
        Measure::Distance {
            joint: "RIndexEnd".to_owned(),
            to: stand.object.to_array(),
        },
    ];
    // Uniform 4-code sampling grid of the curves, independent of how densely
    // the baked file is keyed (every curve is read at these times alone).
    let times = Times {
        start: Some(FIRST),
        end: Some(LAST),
        step: Some(4.0),
    }
    .resolve(&animation)?;
    let measurements = measures
        .iter()
        .map(|wanted| measure(&rig, &animation, wanted, &times))
        .collect::<Result<Vec<_>, _>>()?;
    println!(
        "ground at z = {:.2}, object at {:.1} cm above it",
        ground,
        stand.object.z - ground
    );
    println!(" time    hips  knee L  knee R  fingertip  slip L  slip R  to object");
    for (row, time) in times.iter().enumerate() {
        let value = |index: usize| measurements[index].samples[row].1;
        // A knee's flexion is 180° minus the angle between thigh and shin.
        println!(
            "{time:5.0} {:7.1} {:7.1} {:7.1} {:10.1} {:7.2} {:7.2} {:10.1}",
            value(0),
            180.0 - value(1),
            180.0 - value(2),
            value(3),
            value(4),
            value(5),
            value(6)
        );
    }
    let at = |index: usize, time: f64| {
        measurements[index]
            .samples
            .iter()
            .find(|(sample, _)| (*sample - time).abs() < 1.0e-6)
            .map(|(_, value)| *value)
    };
    println!(
        "furthest a ball of the foot slipped: left {:.2} cm, right {:.2} cm; the fingertip is {:.2} cm from the object at the grasp",
        measurements[4].max.unwrap_or_default(),
        measurements[5].max.unwrap_or_default(),
        at(6, GRASP.1).unwrap_or_default()
    );
    Ok(())
}

fn vec3(translation: [f64; 3]) -> Vec3 {
    Vec3::from_array(translation.map(|value| value as f32))
}

/// A world linear map across the character's sagittal plane: each of its three
/// axes reflected in the plane whose normal is `normal`.
fn mirrored(basis: Mat3, normal: Vec3) -> Mat3 {
    let reflect = |axis: Vec3| axis - 2.0 * axis.dot(normal) * normal;
    Mat3::from_cols(
        reflect(basis.x_axis),
        reflect(basis.y_axis),
        reflect(basis.z_axis),
    )
}

/// A world linear map as the three columns a configuration names it by.
fn columns(basis: Mat3) -> [[f32; 3]; 3] {
    [
        basis.x_axis.to_array(),
        basis.y_axis.to_array(),
        basis.z_axis.to_array(),
    ]
}

fn horizontal(vector: Vec3) -> Vec3 {
    Vec3::new(vector.x, vector.y, 0.0).normalize()
}

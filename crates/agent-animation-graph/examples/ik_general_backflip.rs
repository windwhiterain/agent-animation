//! Author a "backflip into a three-point landing" clip into a copy of an
//! asset, as an animation graph whose contacts are solved by `ik_general`.
//!
//! ```text
//! cargo run --release -p agent-animation-graph --example ik_general_backflip -- [source.usdc] [output.usdc] [--json]
//! ```
//!
//! The source is copied and never written to. In the copy the clip's keys from
//! `FIRST` to `LAST` are replaced by full-body keys a graph solves: the body
//! crouches, drives off its toes, turns a full backflip in the air with the
//! knees tucked, lands on both feet, sinks into a deep squat with the right
//! fist on the ground and the left arm thrown back, and stands up again. The
//! stage's time range is set to the new keys, so the copy plays them.
//!
//! What moves the body is nodes: the hips follow a ballistic path and turn
//! about the axis they flip around, the spine and the head pitch about that
//! same axis — a turn about it is the same turn whichever way the body is
//! facing, so the same nodes curl the spine in the air and lean it over the
//! landing. That pose is the motion's trend. The coarse solve has no body
//! joint to move and the fine one is held to it, so a limb target that cannot
//! be met is a target the limb misses, and only a contact moves the body. The
//! limbs are then solved in two layers. The coarse
//! `ik_general` treats adjacent joints that only detail needs as rigid units:
//! the ankles and wrists are locked to their shins and forearms, so the first
//! solve has fewer degrees of freedom and decides which way each limb folds,
//! following the limb ends and fold poles with only the bones constrained. A
//! limb target it cannot meet is a target it misses. The fine `ik_general`
//! opens every joint again and adds the exact contacts and the toe tip curves,
//! refining the coarse motion. It keeps the warm start on — the previous
//! time's solve delta lands on this time's coarse pose — and adds a temporal
//! prior on that delta and orientation targets that hold the body to the pose
//! the nodes wrote, so its corrections stay continuous and the body gives
//! only as far as a contact makes it. What touches is a constraint — each
//! ankle where its foot stands,
//! inside the spans it is planted in, and the right wrist where the fist is on
//! the ground — and the curves the motion asks for are targets, each limb's
//! end and the knee or the elbow that folds to carry it. A constraint is met
//! exactly or the solve fails and says which joint is off and by how far;
//! nothing else in this example measures whether it converged, because the
//! solve already says so.
//!
//! Before the graph is composed, each contact is checked against the reach of
//! the limb that has to meet it, from the pose the nodes write. A contact out
//! of reach is named with how far short that pose is: the solve can only meet
//! it by moving the body, and a lean the solve chose is not a lean the motion
//! was given.
//!
//! Every joint that program moves is held to a limit on its swing-twist split:
//! how far it may swing off its axis, and how far it may roll about it. A
//! knee and an elbow are held to their hinge — their twist is the fold, and
//! their swing is the room the fold has to keep the hinge a hinge — and every
//! other joint is held to its own stick, the direction its bone follows. The
//! bound is soft: the solve keeps it unless a contact needs the room, and the
//! report says which joint it could not keep and how far past the bound it
//! went.
//!
//! How the rig stands is read from the asset: which way the hips face, where
//! the ground is, where the ankles and toe tips are, and the pelvis' own axes,
//! which the places in its frame are written in. `--json` prints the same
//! graph for `run_graph`.

use std::collections::BTreeMap;

use agent_animation::MainAxes;
use agent_animation_graph::{
    AnchorConfig, Animation, AxisConfig, Curve, GraphConfig, IkComponentConfig, IkConstraintConfig,
    IkLimitConfig, IkParameterConfig, IkTargetConfig, Measure, MixClipConfig, NodeConfig,
    OrientationConfig, Rig, Times, Track, animated_skeleton, bake, ground, measure, quat,
    swing_twist,
};
use agent_usd::{CharacterScene, SkeletonDef, SkeletonPose, Stage};
use glam::{Mat3, Quat, Vec3};

/// The first and last time code of the authored clip.
const FIRST: f64 = 101.0;
const LAST: f64 = 182.0;

/// The rate the asset's time codes run at, and gravity in the asset's units.
const RATE: f32 = 24.0;
const GRAVITY: f32 = 981.0;

// When things happen, in time codes.
const CROUCH: (f64, f64) = (105.0, 116.0);
const TOE_OFF: f64 = 121.0;
/// The frames of the push in which the foot rolls onto its toe tip: the heel
/// lifts along a curve, and the foot is turned about the tip it stands on.
const ROLL: (f64, f64) = (119.0, TOE_OFF);
/// How far the toes bend as the foot rolls onto its toe tip, keyed in time
/// codes: the curve the foot rolls by, and the one the ankle's place on the
/// ground follows.
const TOE_LIFT_KEYS: &[(f64, f32)] =
    &[(ROLL.0 - 1.0, 0.0), (ROLL.1, TOE_LIFT), (ROLL.1 + 3.0, 0.0)];
/// The times between which the legs are folded as far as they go.
const TUCK: (f64, f64) = (128.0, 131.0);
const TOUCHDOWN: f64 = 137.0;
/// When the landing comes to rest in the squat. It is the end of the drop: a
/// landing that takes longer than this dips below the squat it settles into
/// and the legs cannot reach the ground from there.
const SETTLED: f64 = 143.0;
const RISE: (f64, f64) = (158.0, 178.0);

// Where the hips go, in centimetres behind and above the stand. The depth of
// the crouch is not a constant: it is the depth the push has to start from to
// end at the speed the flight starts with.
const CROUCH_BACK: f32 = 6.0;
const TAKEOFF_BACK: f32 = 0.0;
const TAKEOFF_GAIN: f32 = 1.0;
const LANDING_BACK: f32 = 25.0;
const LAND_DROP: f32 = 1.0;
const HERO_BACK: f32 = 33.0;
/// How deep the landing's squat is. The legs have to fold to it: deeper than
/// this and the knee is bent past what a leg can bend, which is a limit the
/// solve cannot meet and an error it says so. It is also how low the shoulder
/// comes, and the shoulder is what decides whether the fist can reach the
/// ground at all.
const HERO_DEPTH: f32 = 30.0;

// Where the feet stand, and where the right fist meets the ground: ahead of
// the right ankle as it is planted in the landing, and in from it.
const STANCE_WIDTH: f32 = 16.0;
/// How far the knee is bent where the character stands: the stance the legs
/// are in, and the bend that keeps the ankle placeable by the solve.
const STANCE_BEND: f32 = degrees(30.0);
/// What a joint the solve moves is bounded to.
///
/// The bound is measured on the joint's own rotation from its rest pose, on
/// its swing-twist split: the cone its swing may open to, and the range its
/// twist may take.
///
/// The hinge is the axis a knee and an elbow fold about: their twist is the
/// fold, and their swing is the room the fold has to keep the hinge a hinge.
/// Every other joint twists about its stick — the direction its bone follows
/// — and its twist is the roll about that bone.
///
/// The numbers are the joint's own: how far a knee folds, how far a shoulder
/// swings, how far a spine twists. The clip's own range is measured and
/// checked against them, so a bound the rig does not agree with is said out
/// loud rather than silently ignored.
#[derive(Clone, Copy)]
struct Limit {
    /// The axis the joint twists about, in the joint's own frame: the joint's
    /// stick — the direction its bone follows — when it is not named.
    axis: Option<[f32; 3]>,
    /// The cone the swing may open to, in radians. `None` leaves it
    /// unbounded, which is what a joint that turns right around wants.
    swing: Option<f32>,
    /// The range the twist may take, in radians.
    twist: (f32, f32),
}

/// The hinge a knee and an elbow fold about, in the joint's own frame.
const HINGE: [f32; 3] = [1.0, 0.0, 0.0];

/// What every joint the solve moves is bounded to.
const LIMIT_ROOMS: &[(&str, Limit)] = &[
    (
        "LLeg",
        Limit {
            axis: None,
            swing: Some(2.6),
            twist: (-1.0, 1.0),
        },
    ),
    (
        "LKnee",
        Limit {
            axis: Some(HINGE),
            swing: Some(0.35),
            twist: (0.0, 2.9),
        },
    ),
    (
        "LFoot",
        Limit {
            axis: None,
            swing: Some(1.75),
            twist: (-1.1, 1.1),
        },
    ),
    (
        "LArm",
        Limit {
            axis: None,
            swing: Some(3.2),
            twist: (-2.6, 2.6),
        },
    ),
    (
        "LElbow",
        Limit {
            axis: Some(HINGE),
            swing: Some(0.35),
            twist: (-0.15, 2.7),
        },
    ),
    (
        "LHand",
        Limit {
            axis: None,
            swing: Some(1.6),
            twist: (-1.2, 1.2),
        },
    ),
    (
        "RLeg",
        Limit {
            axis: None,
            swing: Some(2.6),
            twist: (-1.0, 1.0),
        },
    ),
    (
        "RKnee",
        Limit {
            axis: Some(HINGE),
            swing: Some(0.35),
            twist: (0.0, 2.9),
        },
    ),
    (
        "RFoot",
        Limit {
            axis: None,
            swing: Some(1.75),
            twist: (-1.1, 1.1),
        },
    ),
    (
        "RArm",
        Limit {
            axis: None,
            swing: Some(3.2),
            twist: (-2.6, 2.6),
        },
    ),
    (
        "RElbow",
        Limit {
            axis: Some(HINGE),
            swing: Some(0.35),
            twist: (-0.15, 2.7),
        },
    ),
    (
        "RHand",
        Limit {
            axis: None,
            swing: Some(1.6),
            twist: (-1.2, 1.2),
        },
    ),
    (
        "Hips",
        Limit {
            axis: None,
            swing: Some(2.4),
            twist: (-3.2, 3.2),
        },
    ),
    (
        "Torso",
        Limit {
            axis: None,
            swing: Some(1.9),
            twist: (-0.5, 0.5),
        },
    ),
    (
        "Chest",
        Limit {
            axis: None,
            swing: Some(1.0),
            twist: (-0.6, 0.6),
        },
    ),
    (
        "UpChest",
        Limit {
            axis: None,
            swing: Some(0.7),
            twist: (-0.4, 0.4),
        },
    ),
    (
        "Neck",
        Limit {
            axis: None,
            swing: Some(1.2),
            twist: (-0.8, 0.8),
        },
    ),
    (
        "Head",
        Limit {
            axis: None,
            swing: Some(1.2),
            twist: (-0.8, 0.8),
        },
    ),
];

/// How far past a limit a breach has to be before the report names it. The
/// penalty's equilibrium sits on the bound, so a limit that was held comes
/// out a hair past it, and that hair is not a breach worth a line.
const BREACH: f32 = 0.01;
const TOE_LIFT: f32 = degrees(45.0);
/// How the leg folds in the air: the thigh's elevation above the horizontal,
/// and how far the knee folds.
const TUCK_THIGH: f32 = degrees(30.0);
const TUCK_FLEXION: f32 = degrees(120.0);
/// How far ahead of the ankle the fist meets the ground in the landing, how
/// far in from it, and how high off the ground it sits: the landing folds
/// the torso flat over the thighs, so the shoulder comes forward over the
/// feet and the hand catches the floor in front of them.
const FIST_REACH: f32 = 27.0;
const FIST_INSIDE: f32 = 2.0;
const FIST_HEIGHT: f32 = 0.0;
/// How hard the end of a limb is drawn to the curve the motion asks it to
/// follow: a preference, which the contacts outrank. The knee and the elbow
/// are drawn to where their limb folds to carry its end — the pole of the
/// fold, which chooses which way the middle joint goes and never where the end
/// is.
const END_DRAW: f32 = 10.0;
const POLE_DRAW: f32 = 1.0;
/// How hard the toe tip is drawn to the ground ahead of the ankle where the
/// foot stands: what keeps the foot flat.
const TIP_DRAW: f32 = 30.0;
/// How hard the fine solve is held to the coarse solve's world orientation on
/// the body: the fine layer refines the contacts and limbs, not the trend the
/// coarse layer already chose.
const FINE_POSE_DRAW: f32 = 30.0;
/// How hard the fine solve is held to the previous time's solution delta: the
/// temporal prior that keeps its corrections from jumping between branches.
const FINE_WARM_WEIGHT: f32 = 100.0;
/// How hard the coarse solve is held to its own previous time's delta.
///
/// The coarse layer decides which way each limb folds, and the fine layer
/// refines what it wrote, so a fold that jumps between two equally good
/// answers at adjacent times is a jump the fine layer keeps: its own prior
/// holds its corrections continuous, not the pose it starts from. Without a
/// prior here, a limb whose targets pull it two ways at once — a wrist the
/// hinge will not let the arm reach, a knee the hip's own bound turns the
/// fold off its hinge — lands in a different answer from one frame to the
/// next. The prior makes the coarse layer's correction move on from the frame
/// before it. It moves the body no more than the regularizer does, because
/// the coarse layer has no body joint to move.
const COARSE_WARM_WEIGHT: f32 = 100.0;

// How far the body turns about the axis it flips around, in degrees. The flip
// counts up to a whole turn; a pitch is positive when the head goes forward.
const FLIP: &[(f64, f32)] = &[
    (118.0, 0.0),
    (121.0, 10.0),
    (124.0, 55.0),
    (126.0, 115.0),
    (130.0, 245.0),
    (132.0, 290.0),
    (135.0, 330.0),
    (137.0, 352.0),
    (140.0, 358.0),
    (142.0, 360.0),
];
const PELVIS_PITCH: &[(f64, f32)] = &[
    (105.0, 0.0),
    (116.0, 22.0),
    (121.0, -6.0),
    (128.0, 14.0),
    (131.0, 14.0),
    (136.0, 0.0),
    (148.0, 20.0),
    (158.0, 20.0),
    (178.0, 0.0),
];
const SPINE_PITCH: &[(f64, f32)] = &[
    (105.0, 0.0),
    (116.0, 40.0),
    (121.0, -12.0),
    (124.0, 55.0),
    (127.0, 95.0),
    (131.0, 100.0),
    (136.0, 85.0),
    (141.0, 72.0),
    (148.0, 72.0),
    (158.0, 72.0),
    (178.0, 0.0),
];
const HEAD_PITCH: &[(f64, f32)] = &[
    (105.0, 0.0),
    (116.0, -20.0),
    (121.0, -10.0),
    (128.0, 25.0),
    (131.0, 25.0),
    (136.0, 0.0),
    (148.0, -80.0),
    (158.0, -80.0),
    (178.0, 0.0),
];
/// How the spine's pitch is shared between the joints that carry it, in the
/// order they are stacked: each of them turns the rest of the spine by its
/// share, so the chest has turned by all of it.
const SPINE_SHARES: [f32; 3] = [0.4, 0.35, 0.25];

// When the arms are taken hold of and let go of, and when the right fist comes
// down to the ground. The fist comes down with the landing: the torso folds
// onto the thighs as the squat takes the drop, and the hand is on the ground
// once the body is down on the legs.
const ARM_TAKE: (f64, f64) = (105.0, 114.0);
const FIST_DOWN: (f64, f64) = (137.0, 145.0);
const ARM_RELEASE: (f64, f64) = (158.0, 178.0);

/// Where the wrists go, as centimetres out to the side, back and up of the
/// shoulder they hang from: the swing back, the reach up over the head, down
/// in front of the chest to the knee in the tuck, and out behind in the
/// landing. The right wrist leaves that curve for the ground as the fist comes
/// down. Every place is inside the arm's reach and none of them is nearer the
/// shoulder than the arm can fold to, so the elbow's own place follows the
/// wrist's without swinging. Nothing is held but the landing pose: the arm is
/// still moving through the top of its throw and through the tuck.
const WRIST: &[(f64, [f32; 3])] = &[
    (114.0, [4.0, 25.0, -22.0]),
    (120.0, [2.0, 5.0, 32.0]),
    (123.0, [2.0, -2.0, 33.0]),
    (126.0, [0.0, -22.0, 12.0]),
    (128.0, [-4.0, -18.0, -3.0]),
    (131.0, [-3.0, -17.0, -2.0]),
    (136.0, [8.0, 4.0, -26.0]),
    (141.0, [10.0, 25.0, 10.0]),
    (158.0, [10.0, 25.0, 10.0]),
];

/// How far each finger joint curls into a fist, in radians.
const FINGER_CURL: [f32; 3] = [1.22, 1.57, 1.05];
const FIST: (f64, f64) = (138.0, 145.0);
const OPEN: (f64, f64) = (160.0, 170.0);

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
        .unwrap_or_else(|| ".dev/HumanFemale.ik_general_backflip.usdc".to_owned());

    // The stance is read from the source, which is never written to.
    let stage = Stage::open(&source)?;
    let scene = CharacterScene::import(&stage)?;
    let skeleton = animated_skeleton(&scene).ok_or("the asset has no animated skeleton")?;
    let axes = match MainAxes::beside(&source) {
        Some(sidecar) => MainAxes::load(&sidecar)?,
        None => MainAxes::default(),
    };
    let definition = &scene.skeletons[skeleton];
    let rig = Rig::new(scene.skeletons[skeleton].clone(), axes);
    let stand = Stand::new(definition, &scene, skeleton, &rig);
    // The bound every joint is held to is the joint's own. The clip's own
    // range is checked against it, so a bound this rig does not agree with is
    // said out loud instead of being quietly broken by every frame.
    for (name, limit) in LIMIT_ROOMS {
        let Some(range) = stand.ranges.get(*name) else {
            continue;
        };
        let swing = limit.swing.unwrap_or(f32::MAX);
        if range.swing.1 > swing || range.twist.0 < limit.twist.0 || range.twist.1 > limit.twist.1 {
            println!(
                "  the clip turns {name} outside the limit it is held to: swing {:.3} of {swing:.3}, twist {:.3}..{:.3} of {:.3}..{:.3}",
                range.swing.1, range.twist.0, range.twist.1, limit.twist.0, limit.twist.1
            );
        }
    }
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
    report_reach(&source, &stand)?;

    std::fs::copy(&source, &output)?;
    if let Some(sidecar) = MainAxes::beside(&source) {
        std::fs::copy(&sidecar, MainAxes::sidecar(&output))?;
    }
    let stage = Stage::open(&output)?;
    let mut scene = CharacterScene::import(&stage)?;
    let stack = config.build()?.compose()?;
    let solved = stack.animation();
    let summary = solved.curve_summary();
    println!(
        "curves after graph (step 1): {} sampled uniformly on the operation grid, {} still sparse authored",
        summary.sampled, summary.authored
    );
    let report = bake(&mut scene, &stage, skeleton, stack.rig(), solved)?;
    stage.set_time_range(FIRST, LAST)?;
    scene.save(&stage)?;
    println!(
        "authored {} keys at {} times into {output}; the stage plays {FIRST}..{LAST}",
        report.keys, report.times
    );
    for joint in &report.skipped {
        println!("  the clip does not list {joint}, so its keys were not written");
    }

    report_motion(&output, &stand)?;
    Ok(())
}

/// What the pose the nodes write cannot reach: each contact against the length
/// of the limb that has to meet it, from where that pose leaves the limb's
/// root, inside the spans the contact is in force.
///
/// A contact out of reach is one the solve can only meet by moving the body,
/// and that lean is the solve's rather than the motion's — so it is said
/// before the solve is asked for it, with how far short the pose is.
fn report_reach(source: &str, stand: &Stand) -> Result<(), Box<dyn std::error::Error>> {
    let mut authored_nodes = authored_nodes(stand);
    authored_nodes.insert(
        0,
        NodeConfig::Import {
            id: "char".to_owned(),
            asset: source.to_owned(),
            skeleton: None,
        },
    );
    let authored = GraphConfig {
        times: times(),
        nodes: authored_nodes,
    };
    let stack = authored.build()?.compose()?;
    let animation = stack.animation();
    let rig = stack.rig();
    let contacts: [(&str, &str, f32, Box<dyn Fn(f64) -> Vec3>, &[(f64, f64)]); 3] = [
        (
            "LFoot",
            "LLeg",
            stand.thigh[LEFT] + stand.shin[LEFT],
            Box::new(|time| stand.ankle_at(LEFT, time)),
            &[(FIRST, TOE_OFF), (TOUCHDOWN, LAST)],
        ),
        (
            "RFoot",
            "RLeg",
            stand.thigh[RIGHT] + stand.shin[RIGHT],
            Box::new(|time| stand.ankle_at(RIGHT, time)),
            &[(FIRST, TOE_OFF), (TOUCHDOWN, LAST)],
        ),
        (
            "RHand",
            "RArm",
            stand.upper[RIGHT] + stand.fore[RIGHT],
            Box::new(|_| stand.fist),
            &[(FIST_DOWN.1, ARM_RELEASE.0)],
        ),
    ];
    println!("the contacts against the reach of the limbs from the pose the nodes write:");
    for (joint, root, reach, anchor, spans) in &contacts {
        let Some(index) = rig.joint(root) else {
            continue;
        };
        let mut worst: Option<(f32, f64)> = None;
        for time in FIRST as i64..=LAST as i64 {
            let time = time as f64;
            if !spans
                .iter()
                .any(|(start, end)| time >= *start && time <= *end)
            {
                continue;
            }
            let pose = animation.pose(rig, time);
            let distance = (anchor(time) - pose.world[index].w_axis.truncate()).length();
            if worst.is_none_or(|(far, _)| distance > far) {
                worst = Some((distance, time));
            }
        }
        match worst {
            Some((distance, time)) if distance > *reach => println!(
                "  {joint} is {:.1} cm beyond what the limb reaches from {root} at time {time:.0} ({distance:.1} cm of {reach:.1}): the solve meets it by moving the body",
                distance - reach,
            ),
            Some((distance, time)) => println!(
                "  {joint} is within reach of {root}: {distance:.1} cm of {reach:.1} at time {time:.0}",
            ),
            None => {}
        }
    }
    Ok(())
}

/// How the character stands: everything the graph's configuration needs that
/// has to be read from the asset.
struct Stand {
    frame: Frame,
    /// Where the hips stand, and the pelvis' own axes there.
    hips: Vec3,
    pelvis_axes: Mat3,
    /// Where each hip joint is in those axes, and how long each thigh and each
    /// shin is: what the tuck is folded out of. The two sides are not the same
    /// length, so each is kept apart.
    hip_joint: [Vec3; 2],
    thigh: [f32; 2],
    shin: [f32; 2],
    /// The axis each knee folds about, in the pelvis' own axes, and which way
    /// round that is.
    hinge: [Vec3; 2],
    fold_sign: [f32; 2],
    /// Where each ankle is planted.
    ankle: [Vec3; 2],
    /// What carries each ankle to its toe tip under the foot as the animation
    /// has it.
    tip_offset: [Vec3; 2],
    /// Where each ankle is when the foot leaves the ground — rolled up onto
    /// its toe tip — and where it is when the foot lands on it again.
    takeoff: [Vec3; 2],
    landing: [Vec3; 2],
    /// Where the right fist meets the ground in the landing.
    fist: Vec3,
    /// Where each wrist is from its shoulder in the pose the motion starts
    /// from: where the arm is let go of.
    hang: [Vec3; 2],
    /// Where the shoulder is from the hips in that pose, split at the joints
    /// the spine turns about: the turn nodes turn each of them about the same
    /// world axis, so the shoulder ends up at the sum of these, each turned by
    /// the angle its joint has by then.
    torso: Vec3,
    chest: Vec3,
    upchest: Vec3,
    shoulder: [Vec3; 2],
    /// How long each upper arm and each forearm is: what the arm's fold is
    /// folded out of.
    upper: [f32; 2],
    fore: [f32; 2],
    /// The axis each elbow folds about, in the world as that pose has it, and
    /// which way round that is.
    elbow_hinge: [Vec3; 2],
    elbow_fold: [f32; 2],
    /// Every joint that sits on a bone, by the path the configuration names it
    /// by: the bones the solve is not allowed to stretch.
    bones: Vec<String>,
    /// The range each bounded joint turns in over the clip, measured from its
    /// rest pose: the bound the solve may take it to.
    ranges: BTreeMap<String, Range>,
}

/// The character in the world: which way it faces and where the ground is.
struct Frame {
    forward: Vec3,
    left: Vec3,
    ground: f32,
}

/// The swing and the twist a joint turns in over the clip, from its rest
/// pose: the lowest and the highest of each.
#[derive(Clone, Copy)]
struct Range {
    swing: (f32, f32),
    twist: (f32, f32),
}

/// The range each bounded joint turns in over the clip, measured from its rest
/// pose on its swing-twist split.
///
/// The bound a joint is held to is the joint's own, not the clip's: the clip
/// is a walk, and a walk never folds a knee as far as a backflip does. The
/// clip's own range is measured anyway, so that a bound the rig does not
/// agree with — a knee that bends the other way round, a shoulder that rolls
/// where it should swing — is caught before the solve is asked to keep it.
fn joint_ranges(rig: &Rig, scene: &CharacterScene, skeleton: usize) -> BTreeMap<String, Range> {
    let mut ranges: BTreeMap<String, Range> = BTreeMap::new();
    for time in FIRST as i64..=LAST as i64 {
        let pose = scene.evaluate(skeleton, time as f64);
        for (name, limit) in LIMIT_ROOMS {
            let index = rig
                .joint(name)
                .unwrap_or_else(|| panic!("the skeleton has no joint {name}"));
            let axis = match limit.axis {
                Some(axis) => Vec3::from_array(axis),
                None => rig.twist_axis(index, &pose.local, &pose.world),
            };
            let change =
                quat(rig.rest(index).rotation).conjugate() * quat(pose.local[index].rotation);
            let split = swing_twist(change, axis);
            let range = ranges.entry((*name).to_owned()).or_insert(Range {
                swing: (f32::MAX, f32::MIN),
                twist: (f32::MAX, f32::MIN),
            });
            range.swing.0 = range.swing.0.min(split.swing);
            range.swing.1 = range.swing.1.max(split.swing);
            range.twist.0 = range.twist.0.min(split.twist);
            range.twist.1 = range.twist.1.max(split.twist);
        }
    }
    ranges
}

impl Stand {
    fn new(definition: &SkeletonDef, scene: &CharacterScene, skeleton: usize, rig: &Rig) -> Self {
        let joint = |name: &str| {
            definition
                .joint_index(name)
                .unwrap_or_else(|| panic!("the skeleton has no joint {name}"))
        };
        let position = |pose: &SkeletonPose, name: &str| pose.world[joint(name)].w_axis.truncate();
        let direction = |pose: &SkeletonPose, name: &str, axis: Vec3| {
            (Mat3::from_mat4(pose.world[joint(name)]) * axis).normalize_or_zero()
        };
        // The pose the motion starts from: the asset's own key at the first
        // time the clip plays, which is the pose the stance is measured in.
        let base = scene.evaluate(skeleton, FIRST);
        // The pose each foot lies flat in. The first key is no stand — the
        // feet are a stride apart and one of them is in the air — so the
        // stance is built from the moment of the clip at which that foot's
        // ankle is lowest, which is the moment its foot is flat.
        let flat_time = [LEFT, RIGHT].map(|side| {
            let name = ["L", "R"][side];
            lowest_time(scene, definition, skeleton, joint(&format!("{name}Foot")))
        });
        let flat: [SkeletonPose; 2] = flat_time.map(|time| scene.evaluate(skeleton, time));
        let frame = Frame {
            forward: horizontal(-direction(&base, "Hips", Vec3::Y)),
            left: horizontal(direction(&base, "Hips", Vec3::X)),
            ground: ground(scene, skeleton, flat_time[LEFT]),
        };

        // The feet stand a stance width apart under the hip joints, the way
        // the character stands in the flat pose.
        let middle = (position(&base, "LLeg") + position(&base, "RLeg")) * 0.5;
        let ankle_height = [LEFT, RIGHT].map(|side| {
            let name = ["L", "R"][side];
            position(&flat[side], &format!("{name}Foot")).z - frame.ground
        });
        let ankle = [LEFT, RIGHT].map(|side| {
            let across = if side == LEFT { 1.0 } else { -1.0 };
            let point = Vec3::new(middle.x, middle.y, frame.ground)
                + frame.left * (STANCE_WIDTH * 0.5 * across);
            Vec3::new(point.x, point.y, frame.ground + ankle_height[side])
        });
        // Where the toe tip is when the foot lies flat on the ground: the
        // offset from the ankle to the toe tip, taken from the pose that foot
        // lies flat in and written in the stance's own axes — the length of
        // the foot ahead of the ankle and the height the toe tip is below it.
        //
        // It is measured from the flat pose and not from the pose the motion
        // starts from: the first key has the feet a stride apart and one of
        // them turned, and a toe tip taken from there asks the solve for a
        // foot in a place the stance does not have it — which is a foot
        // twisted under its own leg, not a foot on the ground. Measured the
        // other way round, with the toe tip above the ankle it is under, the
        // foot is pitched up off the ground instead of standing on it.
        let tip_offset = [LEFT, RIGHT].map(|side| {
            let name = ["L", "R"][side];
            let offset = position(&flat[side], &format!("{name}Tip"))
                - position(&flat[side], &format!("{name}Foot"));
            frame.forward * offset.dot(frame.forward) + Vec3::Z * offset.z
        });
        // The hips stand where the shorter leg is bent, not locked: over the
        // planted feet, with the pelvis lying as the first key has it.
        let pelvis_axes = Mat3::from_mat4(base.world[joint("Hips")]);
        // Every limb bone as the pose the motion starts from has it: the offset
        // from the joint above it in the world, so its length is the distance
        // the pins write in and not the shorter one its own local translation
        // gives when the chain above it is scaled.
        let bone = |side: usize, from: &str, to: &str| {
            let name = ["L", "R"][side];
            position(&base, &format!("{name}{to}")) - position(&base, &format!("{name}{from}"))
        };
        let thigh = [LEFT, RIGHT].map(|side| bone(side, "Leg", "Knee").length());
        let shin = [LEFT, RIGHT].map(|side| bone(side, "Knee", "Foot").length());
        let upper = [LEFT, RIGHT].map(|side| bone(side, "Arm", "Elbow").length());
        let fore = [LEFT, RIGHT].map(|side| bone(side, "Elbow", "Hand").length());
        // How far the hip is from the ankle of a leg bent by `STANCE_BEND`: the
        // reach the stance stands at.
        //
        // The bend is what makes the stance solvable. A leg at full extension
        // cannot be placed: the ankle's distance from the hip is then a
        // direction no joint can move — the thigh swings the ankle on a
        // sphere, the shin swings it on another, and where the two meet
        // straight there is nothing left to move it along the leg. The solve
        // then creeps at a few percent a sweep and a contact it can reach
        // never quite meets. Bent, the same contact takes a few sweeps.
        let bent = |side: usize| {
            let (thigh, shin) = (thigh[side], shin[side]);
            (thigh * thigh + shin * shin + 2.0 * thigh * shin * STANCE_BEND.cos()).sqrt()
        };
        let reach = bent(LEFT).min(bent(RIGHT));
        let hips = position(&base, "Hips");
        let hip_joint = position(&base, "RLeg") - hips;
        let planted = ankle[RIGHT];
        let apart = Vec3::new(
            hips.x + hip_joint.x - planted.x,
            hips.y + hip_joint.y - planted.y,
            0.0,
        )
        .length();
        let height = planted.z + (reach * reach - apart * apart).max(0.0).sqrt();
        let hips = Vec3::new(hips.x, hips.y, height - hip_joint.z);

        // The knee's hinge, and which way round it folds: the side the shin is
        // turned to from the thigh in the pose the motion starts from.
        let hinge = [LEFT, RIGHT].map(|side| {
            let name = ["LKnee", "RKnee"][side];
            pelvis_axes.inverse() * Mat3::from_mat4(base.world[joint(name)]).x_axis
        });
        let fold_sign = [LEFT, RIGHT].map(|side| {
            let name = ["L", "R"][side];
            let thigh = (position(&base, &format!("{name}Knee"))
                - position(&base, &format!("{name}Leg")))
            .normalize();
            let shin = (position(&base, &format!("{name}Foot"))
                - position(&base, &format!("{name}Knee")))
            .normalize();
            hinge[side].dot(thigh.cross(shin)).signum()
        });

        // The fist lands in front of the right foot as the feet land, inside
        // of it, where the shoulder comes down over it: the landing folds the
        // torso flat over the thighs, so the shoulder ends up over the feet
        // and the hand catches the floor ahead of them.
        let fist = ankle[RIGHT] - frame.forward * LANDING_BACK
            + frame.forward * FIST_REACH
            + frame.left * FIST_INSIDE;

        // The arm's fold, as the leg's is: how long the two bones are, the axis
        // the elbow folds about and which way round. And where the shoulder is
        // from the hips, split at the joints the spine turns about, and where
        // the wrist is from the shoulder: all in the world as the pose the
        // motion starts from has it.
        let elbow_hinge = [LEFT, RIGHT].map(|side| {
            let name = ["LElbow", "RElbow"][side];
            Mat3::from_mat4(base.world[joint(name)]).x_axis
        });
        let elbow_fold = [LEFT, RIGHT].map(|side| {
            let name = ["L", "R"][side];
            let upper = (position(&base, &format!("{name}Elbow"))
                - position(&base, &format!("{name}Arm")))
            .normalize();
            let fore = (position(&base, &format!("{name}Hand"))
                - position(&base, &format!("{name}Elbow")))
            .normalize();
            elbow_hinge[side].dot(upper.cross(fore)).signum()
        });
        let bones = definition
            .joints
            .iter()
            .zip(&definition.parents)
            .filter(|(_, parent)| **parent >= 0)
            .map(|(name, _)| name.clone())
            .collect();
        Self {
            hips,
            pelvis_axes,
            hip_joint: [LEFT, RIGHT].map(|side| {
                let name = ["LLeg", "RLeg"][side];
                pelvis_axes.inverse() * (position(&base, name) - position(&base, "Hips"))
            }),
            thigh,
            shin,
            hinge,
            fold_sign,
            ankle,
            tip_offset,
            takeoff: [LEFT, RIGHT]
                .map(|side| planted_ankle(ankle[side], tip_offset[side], TOE_LIFT, &frame)),
            landing: [LEFT, RIGHT].map(|side| ankle[side] - frame.forward * LANDING_BACK),
            fist: Vec3::new(fist.x, fist.y, frame.ground + FIST_HEIGHT),
            hang: [LEFT, RIGHT].map(|side| {
                let name = ["LHand", "RHand"][side];
                position(&base, name) - position(&base, ["LArm", "RArm"][side])
            }),
            torso: position(&base, "Torso") - position(&base, "Hips"),
            chest: position(&base, "Chest") - position(&base, "Torso"),
            upchest: position(&base, "UpChest") - position(&base, "Chest"),
            shoulder: [LEFT, RIGHT].map(|side| {
                let name = ["LArm", "RArm"][side];
                position(&base, name) - position(&base, "UpChest")
            }),
            upper,
            fore,
            elbow_hinge,
            elbow_fold,
            bones,
            ranges: joint_ranges(rig, scene, skeleton),
            frame,
        }
    }

    /// A place written as centimetres out to the side, back and up of the
    /// hips, in the pelvis' own frame: the coordinates a `frame` anchor takes.
    fn pelvis(&self, out: f32, back: f32, up: f32) -> [f32; 3] {
        let world = self.frame.left * out - self.frame.forward * back + Vec3::Z * up;
        (self.pelvis_axes.inverse() * world).to_array()
    }

    /// The tuck place in the pelvis' own frame, as the ankle's offset from the
    /// hip joint: the heel as far from the hip joint as the leg folds to, the
    /// thigh up at `TUCK_THIGH` and the knee folded by `TUCK_FLEXION`. The fold
    /// lies in the pelvis' sagittal plane, so the two legs differ only by the
    /// lengths of their bones.
    fn heel(&self, side: usize) -> Vec3 {
        let (thigh_up, thigh_forward) = TUCK_THIGH.sin_cos();
        let (shin_up, shin_forward) = (TUCK_THIGH - TUCK_FLEXION).sin_cos();
        Vec3::from_array(self.pelvis(
            0.0,
            -self.thigh[side] * thigh_forward - self.shin[side] * shin_forward,
            self.thigh[side] * thigh_up + self.shin[side] * shin_up,
        ))
    }

    /// Where the graph leaves the hips at `time` — the `move` before the legs
    /// put them on `hips_path`, the `turn` after it pitched them by the flip —
    /// as the place they are and the linear map that carries their own frame.
    fn pelvis_at(&self, time: f64) -> (Vec3, Mat3) {
        let (back, up) = hips_path(time);
        let angle = degrees(keyed(PELVIS_PITCH, time) - keyed(FLIP, time));
        let turned =
            Mat3::from_quat(Quat::from_axis_angle(self.frame.left, angle)) * self.pelvis_axes;
        (
            self.hips + self.frame.forward * -back + Vec3::Z * up,
            turned,
        )
    }

    /// Where a place written in the pelvis' own frame is at `time`.
    fn pelvis_place(&self, time: f64, offset: Vec3) -> Vec3 {
        let (hips, turned) = self.pelvis_at(time);
        hips + turned * offset
    }

    /// How far the chest has turned about the axis the body flips around since
    /// the pose the motion starts from, in radians: the pelvis' own turn and
    /// the spine's.
    fn chest_angle(&self, time: f64) -> f32 {
        degrees(keyed(PELVIS_PITCH, time) - keyed(FLIP, time) + keyed(SPINE_PITCH, time))
    }

    /// The linear map that turn is.
    fn chest_turn(&self, time: f64) -> Mat3 {
        Mat3::from_quat(Quat::from_axis_angle(
            self.frame.left,
            self.chest_angle(time),
        ))
    }

    /// Where the shoulder is at `time`, in the world: the chain the spine
    /// turns, each link turned by the angle its joint has by then.
    fn shoulder_at(&self, side: usize, time: f64) -> Vec3 {
        let pelvis = degrees(keyed(PELVIS_PITCH, time) - keyed(FLIP, time));
        let spine = degrees(keyed(SPINE_PITCH, time));
        let turn = |angle: f32| Mat3::from_quat(Quat::from_axis_angle(self.frame.left, angle));
        let (hips, _) = self.pelvis_at(time);
        hips + turn(pelvis) * self.torso
            + turn(pelvis + spine * SPINE_SHARES[0]) * self.chest
            + turn(pelvis + spine * (SPINE_SHARES[0] + SPINE_SHARES[1])) * self.upchest
            + turn(pelvis + spine) * self.shoulder[side]
    }

    /// Where a wrist is at `time`: one curve that leaves the arm where it hangs
    /// in the pose the motion starts from, goes through the places the arm
    /// goes — back, up over the head, down to the knees in the tuck, and out
    /// behind in the landing — and comes back to hang there again. It is
    /// written from the shoulder in the chest's own frame, so the hand turns
    /// with the chest and not only with the pelvis; the right wrist leaves
    /// that curve for the ground as the fist comes down.
    fn wrist_at(&self, side: usize, time: f64) -> Vec3 {
        let chest = self.chest_turn(time);
        let shoulder = self.shoulder_at(side, time);
        let hang = shoulder + chest * self.hang[side];
        let mut place = hang.lerp(
            shoulder + chest * self.swing_offset(side, time),
            Track::through([(ARM_TAKE.0, 0.0), (ARM_TAKE.1, 1.0)]).at(time),
        );
        if side == RIGHT && time > FIST_DOWN.0 {
            let down = Track::through([
                (FIST_DOWN.0, 0.0),
                (FIST_DOWN.1, 1.0),
                (ARM_RELEASE.0, 1.0),
                (ARM_RELEASE.1, 0.0),
            ])
            .at(time);
            // The fist goes to the place on the ground, the same place the
            // constraint holds it at. A target that stopped short of it — at
            // the end of what the arm reaches — would pull against the
            // constraint instead of with it, and the two would settle on a
            // compromise neither of them asked for.
            //
            // The arm leaves the curve it was on at the moment it starts
            // down, and the place it leaves is carried by the chest from then
            // on. That curve swings the hand back behind the shoulder over
            // the same frames, and a path that goes on following it while it
            // turns to the ground is two paths at once.
            let from = shoulder + chest * self.swing_offset(RIGHT, time.min(FIST_DOWN.0));
            place = self.reach(side, time, from, self.fist, down);
        }
        place.lerp(
            hang,
            Track::through([(ARM_RELEASE.0, 0.0), (ARM_RELEASE.1, 1.0)]).at(time),
        )
    }

    /// Where the swing curve puts the wrist at `time`, from the shoulder, in
    /// the chest's own frame: out to the side, back and up.
    fn swing_offset(&self, side: usize, time: f64) -> Vec3 {
        let out = [1.0, -1.0][side];
        let keys = WRIST
            .iter()
            .map(|(key, [sideways, back, up])| {
                (
                    *key,
                    (self.frame.left * (sideways * out) - self.frame.forward * back + Vec3::Z * up)
                        .to_array(),
                )
            })
            .collect::<Vec<_>>();
        Vec3::from_array(Track::through(keys).at(time))
    }

    /// A place `amount` of the way from `from` to `to`, as the shoulder at
    /// `time` sees them: the direction turns along the arc between the two
    /// while the distance from the shoulder runs from one to the other.
    ///
    /// The straight line between two places a hand can be is not a path a
    /// hand can take. When the two lie on opposite sides of the shoulder the
    /// line passes within a hand's width of it, and a wrist that close asks
    /// the elbow for a fold it does not have and leaves the elbow's side
    /// undefined. Turning about the shoulder while the arm lengthens keeps
    /// the wrist as far from it as the two ends are.
    fn reach(&self, side: usize, time: f64, from: Vec3, to: Vec3, amount: f32) -> Vec3 {
        let shoulder = self.shoulder_at(side, time);
        let (from, to) = (from - shoulder, to - shoulder);
        let (from_length, to_length) = (from.length(), to.length());
        let direction = arc(from.normalize_or_zero(), to.normalize_or_zero(), amount);
        shoulder + direction * (from_length + (to_length - from_length) * amount)
    }

    /// Where the knee is when the ankle is `offset` from the hip joint, both in
    /// the pelvis' own frame: the thigh turned from the line between them by
    /// the angle the two bones make, the way the knee folds.
    fn knee_at(&self, side: usize, offset: Vec3) -> Vec3 {
        let direction = offset.normalize_or_zero();
        // The distance is held inside what the two bones reach, as `elbow_at`
        // holds it: a pin writes the joint's offset from its parent, and the
        // solve puts the animation's own bone back, so an offset longer or
        // shorter than the bone is a limb the solve cannot fold to its place.
        let (thigh, shin) = (self.thigh[side], self.shin[side]);
        let distance = offset
            .length()
            .clamp((thigh - shin).abs() + 1.0, thigh + shin);
        let angle = ((thigh * thigh + distance * distance - shin * shin)
            / (2.0 * thigh * distance))
            .clamp(-1.0, 1.0)
            .acos();
        // The knee sticks out across the line to the ankle and the hinge, the
        // way the hinge turns the shin away from it, as `elbow_at` does it:
        // turning the line about the hinge itself only gives a place the two
        // bones reach while the hinge is square to the line.
        let out = direction.cross(self.hinge[side]).normalize_or_zero() * self.fold_sign[side];
        (direction * angle.cos() + out * angle.sin()) * thigh
    }

    /// Where the knee is at `time`, in the world: the leg folded to carry the
    /// ankle where `ankle_at` puts it.
    fn knee_place(&self, side: usize, time: f64) -> Vec3 {
        let hip = self.pelvis_place(time, self.hip_joint[side]);
        let (_, turned) = self.pelvis_at(time);
        self.pelvis_place(
            time,
            self.hip_joint[side]
                + self.knee_at(side, turned.inverse() * (self.ankle_at(side, time) - hip)),
        )
    }

    /// Where the elbow is when the wrist is `offset` from the shoulder, both in
    /// the chest's own frame: the upper arm turned from the line between them
    /// by the angle the two bones make, out to the side the hinge turns it to.
    /// A wrist out of reach still gets an elbow on the way to it.
    fn elbow_at(&self, side: usize, offset: Vec3) -> Vec3 {
        let direction = offset.normalize_or_zero();
        let (upper, fore) = (self.upper[side], self.fore[side]);
        let distance = offset
            .length()
            .clamp((upper - fore).abs() + 1.0, upper + fore);
        let angle = ((upper * upper + distance * distance - fore * fore)
            / (2.0 * upper * distance))
            .clamp(-1.0, 1.0)
            .acos();
        // The elbow sticks out across the line to the wrist and the hinge, the
        // way the hinge turns the forearm away from it. Turning the line about
        // the hinge itself only gives the same place while the hinge is square
        // to the line, and the wrist goes all the way round the body.
        let out =
            direction.cross(self.elbow_hinge[side]).normalize_or_zero() * self.elbow_fold[side];
        (direction * angle.cos() + out * angle.sin()) * upper
    }

    /// Where the elbow is at `time`, in the world: the arm folded to carry the
    /// wrist where `wrist_at` puts it.
    fn elbow_place(&self, side: usize, time: f64) -> Vec3 {
        let chest = self.chest_turn(time);
        let shoulder = self.shoulder_at(side, time);
        shoulder
            + chest
                * self.elbow_at(
                    side,
                    chest.inverse() * (self.wrist_at(side, time) - shoulder),
                )
    }

    /// Where the ankle is at `time`: on the ground — flat where it stands, then
    /// rolled up onto its toe tip as the heel lifts — and in the air one curve
    /// up through the tuck and down to where it lands. The pin writes it on
    /// the bone the leg's constraint anchors on, so the ankle never has to
    /// jump from one of them to another.
    ///
    /// In the air the curve is the leg's own fold, and the fold is made in the
    /// pelvis' own frame, where the leg is one pose turning into another: the
    /// ankle runs from where the leg has it on the ground — the pose it left in,
    /// or the one it lands in — to where the tuck has it, along the arc between
    /// the two directions and between the two distances from the hip joint.
    /// Both ends are the leg as the pelvis holds it, so the fold does not
    /// depend on how far the body has turned by then. Moving between the two
    /// end places in the world instead would cut across the hip joint as the
    /// body turns, and leave the knee at its limit.
    fn ankle_at(&self, side: usize, time: f64) -> Vec3 {
        if time <= TOE_OFF {
            return planted_ankle(
                self.ankle[side],
                self.tip_offset[side],
                toe_lift(time),
                &self.frame,
            );
        }
        if time >= TOUCHDOWN {
            return self.landing[side];
        }
        let amount = Track::through([
            (TOE_OFF, 0.0),
            (TUCK.0, 1.0),
            (TUCK.1, 1.0),
            (TOUCHDOWN, 0.0),
        ])
        .at(time);
        let (left, ground) = if time <= TUCK.1 {
            (TOE_OFF, self.takeoff[side])
        } else {
            (TOUCHDOWN, self.landing[side])
        };
        // The leg as the pelvis holds it at `left`: the ankle's offset from the
        // hip joint, in the pelvis' own frame.
        let (_, left_turn) = self.pelvis_at(left);
        let from = left_turn.inverse() * (ground - self.pelvis_place(left, self.hip_joint[side]));
        let tuck = self.heel(side);
        let reach = from.length();
        self.pelvis_place(
            time,
            self.hip_joint[side]
                + arc(from.normalize(), tuck.normalize(), amount)
                    * (reach + (tuck.length() - reach) * amount),
        )
    }
}

/// The time of the played clip at which a joint is lowest: for an ankle, the
/// moment its foot stands flat on the ground.
fn lowest_time(
    scene: &CharacterScene,
    definition: &SkeletonDef,
    skeleton: usize,
    joint: usize,
) -> f64 {
    let clip = definition
        .clip
        .as_ref()
        .and_then(|path| scene.clips.iter().find(|clip| &clip.path == path));
    let range = clip.and_then(|clip| clip.playback_range());
    let height = |time: f64| scene.evaluate(skeleton, time).world[joint].w_axis.z;
    clip.map(|clip| clip.sample_times())
        .unwrap_or_default()
        .into_iter()
        .filter(|time| range.is_none_or(|(start, end)| *time >= start && *time <= end))
        .min_by(|left, right| height(*left).total_cmp(&height(*right)))
        .unwrap_or(0.0)
}

/// Where the ankle is when the foot stands on the ground with its toes bent by
/// `lift`: the toe tip stays where it stands while the foot turns about it.
fn planted_ankle(ankle: Vec3, tip_offset: Vec3, lift: f32, frame: &Frame) -> Vec3 {
    ankle + tip_offset - Quat::from_axis_angle(heel_axis(frame), lift) * tip_offset
}

/// How far the toes are bent at `time`.
fn toe_lift(time: f64) -> f32 {
    Track::through(TOE_LIFT_KEYS.to_vec()).at(time)
}

/// The unit vector `amount` of the way from `from` to `to` along the arc
/// between them.
fn arc(from: Vec3, to: Vec3, amount: f32) -> Vec3 {
    let angle = from.angle_between(to);
    let (sin, _) = angle.sin_cos();
    if sin < 1.0e-5 {
        return to;
    }
    (from * ((1.0 - amount) * angle).sin() + to * (amount * angle).sin()) / sin
}

/// The times the graph samples: every time code the clip plays, one apart.
fn times() -> Times {
    Times {
        start: Some(FIRST),
        end: Some(LAST),
        step: Some(1.0),
    }
}

/// The nodes that write the motion's trend: the body, and nothing else. The
/// pose they add up to is what the two solves start from, and what the
/// contacts are checked against before the graph is composed.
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

/// Give the linear chain an import node to read from.
fn with_char_import(mut nodes: Vec<NodeConfig>, source: &str) -> Vec<NodeConfig> {
    nodes.insert(
        0,
        NodeConfig::Import {
            id: "char".to_owned(),
            asset: source.to_owned(),
            skeleton: None,
        },
    );
    nodes
}

fn authored_nodes(stand: &Stand) -> Vec<NodeConfig> {
    let frame = &stand.frame;
    // The axis the body flips around. A turn about it is the same turn
    // whichever way the body faces, so the same nodes pitch the spine over
    // the crouch, curl it in the air and lean it over the landing.
    let axis = AxisConfig::World(frame.left.to_array());
    // The motion is built on the pose the clip starts from — the same pose the
    // stance is measured in. Held at any other time, the body starts out
    // facing another way than the feet are put in, and the solve turns the
    // hips to square them up: the character stands sideways to its own stance.
    let mut nodes = vec![NodeConfig::Freeze {
        id: "freeze".to_owned(),
        input: "char".to_owned(),
        at: FIRST,
    }];

    // The hips follow the jump: down into the crouch, up off the toes, a
    // parabola in the air, down into the squat, and back up.
    push_chain!(
        nodes,
        Move {
            joint: "Hips".to_owned(),
            to: Some(stand.hips.to_array()),
            by: Some(every_time(|time| {
                let (back, up) = hips_path(time);
                (frame.forward * -back + Vec3::Z * up).to_array()
            })),
            emit: None,
        }
    );
    push_chain!(
        nodes,
        Turn {
            joint: "Hips".to_owned(),
            axis: axis.clone(),
            angle: every_time(|time| degrees(keyed(PELVIS_PITCH, time) - keyed(FLIP, time))),
            emit: None,
        }
    );
    for (joint, share) in ["Torso", "Chest", "UpChest"].into_iter().zip(SPINE_SHARES) {
        push_chain!(
            nodes,
            Turn {
                joint: joint.to_owned(),
                axis: axis.clone(),
                angle: every_time(|time| degrees(keyed(SPINE_PITCH, time) * share)),
                emit: None,
            }
        );
    }
    for (joint, share) in [("Neck", 0.45), ("Head", 0.55)] {
        push_chain!(
            nodes,
            Turn {
                joint: joint.to_owned(),
                axis: axis.clone(),
                angle: every_time(|time| degrees(keyed(HEAD_PITCH, time) * share)),
                emit: None,
            }
        );
    }

    // The foot rolls onto its toe tip about the heel's axis: the same axis the
    // toe tip's place is turned about, so that the two agree and the solve is
    // not asked to put the foot back where the roll left it. The foot follows
    // the leg otherwise — a foot pinned to the world would leave the whole
    // turn of the leg to the ankle, and the ankle is not built for that.
    for side in [LEFT, RIGHT] {
        push_chain!(
            nodes,
            Turn {
                joint: ["LFoot", "RFoot"][side].to_owned(),
                axis: AxisConfig::World(heel_axis(&stand.frame).to_array()),
                angle: every_time(|time| toe_lift(time)),
                emit: None,
            }
        );
    }
    nodes
}

/// The backflip as a graph: one node per thing the motion does.
fn graph(stand: &Stand, source: &str) -> GraphConfig {
    let mut nodes = authored_nodes(stand);
    let last_input = nodes
        .last()
        .map(|node| node.id().to_owned())
        .unwrap_or_else(|| "char".to_owned());
    nodes.push(coarse_body(stand, "coarse".to_owned(), last_input));
    // The fine layer is solved a stretch at a time: the contacts are in force
    // for parts of the clip only, and a constraint holds at every time its
    // node is given. So each stretch is cut out of the coarse solve by a mix,
    // solved with the contacts that hold there, and the stretches are laid
    // back over one clip in order.
    let stretches: [((f64, f64), Contacts); 5] = [
        (
            (FIRST, TOE_OFF),
            Contacts {
                standing: true,
                fist: false,
            },
        ),
        (
            (TOE_OFF + 1.0, TOUCHDOWN - 1.0),
            Contacts {
                standing: false,
                fist: false,
            },
        ),
        (
            (TOUCHDOWN, FIST_DOWN.1 - 1.0),
            Contacts {
                standing: true,
                fist: false,
            },
        ),
        (
            (FIST_DOWN.1, ARM_RELEASE.0),
            Contacts {
                standing: true,
                fist: true,
            },
        ),
        (
            (ARM_RELEASE.0 + 1.0, LAST),
            Contacts {
                standing: true,
                fist: false,
            },
        ),
    ];
    let mut solved: Vec<(String, f64, f64)> = Vec::with_capacity(stretches.len());
    for (index, &((start, end), contacts)) in stretches.iter().enumerate() {
        let cut_id = format!("cut{index}");
        nodes.push(NodeConfig::Mix {
            id: cut_id.clone(),
            inputs: vec!["coarse".to_owned()],
            clips: vec![MixClipConfig {
                input: "coarse".to_owned(),
                from: Some(start),
                to: Some(end),
                at: Some(start),
                stretch: None,
                duration: None,
                blend: None,
            }],
        });
        let fine_id = format!("fine{index}");
        nodes.push(fine_body(stand, fine_id.clone(), cut_id, contacts));
        solved.push((fine_id, start, end));
    }
    nodes.push(NodeConfig::Mix {
        id: "back".to_owned(),
        inputs: solved.iter().map(|(id, _, _)| id.clone()).collect(),
        clips: solved
            .iter()
            .map(|(id, start, end)| MixClipConfig {
                input: id.clone(),
                from: Some(*start),
                to: Some(*end),
                at: Some(*start),
                stretch: None,
                duration: None,
                blend: None,
            })
            .collect(),
    });
    // The right hand closes into a fist as it comes down to the ground.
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
                angle: Track::through([
                    (FIST.0, 0.0),
                    (FIST.1, FINGER_CURL[index % 3]),
                    (OPEN.0, FINGER_CURL[index % 3]),
                    (OPEN.1, 0.0),
                ]),
                emit: None,
            }
        );
    }
    GraphConfig {
        times: times(),
        nodes: with_char_import(nodes, source),
    }
}

/// Which contacts are in force in a stretch of the fine solve.
#[derive(Clone, Copy)]
struct Contacts {
    /// Both ankles where the feet stand.
    standing: bool,
    /// The right wrist where the fist is on the ground.
    fist: bool,
}

/// The exact contacts in force in a stretch of the fine solve: the ankles
/// where the feet stand and, in the stretch that lands on the fist, the right
/// wrist where it is on the ground. A constraint has no weight: the solve
/// meets it exactly or it fails and says which joint is off and by how far.
/// It holds at every sampled time of the node, which is why the fine solve is
/// cut into the stretches the contacts are in force for: in the air the feet
/// are free, and the curve they follow there is a target.
fn contact_constraints(stand: &Stand, contacts: Contacts) -> Vec<IkConstraintConfig> {
    let mut constraints = Vec::new();
    if contacts.standing {
        for side in [LEFT, RIGHT] {
            constraints.push(IkConstraintConfig::Position {
                joint: ["LFoot", "RFoot"][side].to_owned(),
                position: AnchorConfig::Path(every_time(|time| {
                    stand.ankle_at(side, time).to_array()
                })),
            });
        }
    }
    // The right wrist is a contact too: the fist is on the ground for as long
    // as the landing pose is held, and the landing folds the torso flat over
    // the thighs so the shoulder comes down far enough for the arm to put it
    // there. A contact the arm cannot reach is a contact the solve cannot
    // meet, and it says so.
    if contacts.fist {
        constraints.push(IkConstraintConfig::Position {
            joint: "RHand".to_owned(),
            position: AnchorConfig::Point(stand.fist.to_array()),
        });
    }
    constraints
}

/// Every bone is a constraint too: a joint whose offset from its parent is not
/// the one the animation gives it is a joint off its bone, and the solve says
/// which and by how far instead of drawing a limb that is not rigid.
fn bone_constraints(stand: &Stand) -> Vec<IkConstraintConfig> {
    let mut constraints = Vec::new();
    for joint in &stand.bones {
        constraints.push(IkConstraintConfig::Bone {
            joint: joint.clone(),
        });
    }
    constraints
}
/// Everything the motion asks for is a target: where each end is to go, where
/// each knee and elbow folds to carry it there, and — when `toes` is set — where
/// each toe tip is, which is what keeps each foot flat where it stands.
fn body_targets(stand: &Stand, toes: bool) -> Vec<IkTargetConfig> {
    let drawn = |joint: &str, place: Track<[f32; 3]>, weight: f32| IkTargetConfig::Position {
        joint: joint.to_owned(),
        position: AnchorConfig::Path(place),
        weight: Track::through([(FIRST, weight), (LAST, weight)]),
        priority: 0,
    };
    let mut targets = Vec::new();
    for side in [LEFT, RIGHT] {
        targets.push(drawn(
            ["LFoot", "RFoot"][side],
            every_time(|time| stand.ankle_at(side, time).to_array()),
            END_DRAW,
        ));
        // The wrist is drawn all the way through, the air included. A target
        // switched off for the flight and on again at the landing is a hand
        // that is wherever the body left it when the target comes back, and
        // a weight that crosses the regularizer's in a frame or two moves
        // the hand the whole way in one of them. One curve the hand follows
        // is the motion; the arm bends to it, and the body is not asked to.
        targets.push(drawn(
            ["LHand", "RHand"][side],
            every_time(|time| stand.wrist_at(side, time).to_array()),
            END_DRAW,
        ));
        targets.push(drawn(
            ["LKnee", "RKnee"][side],
            every_time(|time| stand.knee_place(side, time).to_array()),
            POLE_DRAW,
        ));
        targets.push(drawn(
            ["LElbow", "RElbow"][side],
            every_time(|time| stand.elbow_place(side, time).to_array()),
            POLE_DRAW,
        ));
        if toes {
            // Where the toe tip is: the length of the foot ahead of the ankle,
            // turned with the roll onto the tip. It is what keeps the foot flat
            // where it stands, and it is a target and not a constraint because in
            // the air the foot follows the leg instead of the ground.
            targets.push(IkTargetConfig::Position {
                joint: ["LTip", "RTip"][side].to_owned(),
                position: AnchorConfig::Path(every_time(|time| {
                    let roll = Quat::from_axis_angle(heel_axis(&stand.frame), toe_lift(time));
                    (stand.ankle_at(side, time) + roll * stand.tip_offset[side]).to_array()
                })),
                weight: Track::through([
                    (FIRST, TIP_DRAW),
                    (TOE_OFF + 3.0, 0.0),
                    (TOUCHDOWN - 2.0, TIP_DRAW),
                    (LAST, TIP_DRAW),
                ]),
                priority: 0,
            });
        }
    }
    targets
}

/// Every joint the solve moves is bounded on how far it may swing and how far
/// it may twist. The bound is what the joint itself can do, and it is soft: the
/// solve prefers to keep it and breaks it only when a contact needs it to. A
/// joint locked inside a chain has no variable in this layer, so it is bounded
/// only in the layer that frees it.
fn body_limits(parameters: &[IkParameterConfig]) -> Vec<IkLimitConfig> {
    let configured = |name: &str| {
        parameters.iter().any(|parameter| match parameter {
            IkParameterConfig::Joint(joint) => joint == name,
            IkParameterConfig::Detailed { joint, .. } => joint == name,
            IkParameterConfig::Chain { chain, .. } => {
                chain.first().is_some_and(|joint| joint == name)
            }
        })
    };
    // Every joint the solve moves is bounded on how far it may swing and how
    // far it may twist. The bound is what the joint itself can do, and it is
    // soft: the solve prefers to keep it and breaks it only when a contact
    // needs it to.
    LIMIT_ROOMS
        .iter()
        .filter(|(name, _)| configured(name))
        .map(|(name, limit)| IkLimitConfig::SwingTwist {
            joint: (*name).to_owned(),
            axis: limit.axis.map(|axis| axis.map(f64::from)),
            swing: limit.swing.map(f64::from),
            twist: Some((f64::from(limit.twist.0), f64::from(limit.twist.1))),
            weight: None,
            priority: 0,
        })
        .collect()
}

/// The coarse limbs: adjacent joints that only detail needs are one rigid unit
/// each, so the first solve has fewer variables and decides which way each
/// limb folds.
///
/// A leg and an arm each keep the joint that carries the limb and the one that
/// folds it; the foot and the hand are locked to the shin and the forearm. No
/// body joint is a parameter here: the hips, spine and head stay where the
/// nodes put them, so a limb target the coarse solve cannot meet — a wrist
/// beyond the arm's reach, a fold the hinge will not make — is a target it
/// misses rather than one the spine leans to. That is the division the two
/// layers are in: the coarse layer finds the folds, the fine layer meets the
/// contacts and gives the body only as far as a contact makes it. The coarse
/// solve draws the limb ends and fold poles with only the bones constrained;
/// the exact contacts and the toe tip curves belong to the fine layer.
fn coarse_parameters() -> Vec<IkParameterConfig> {
    let rotation = |joint: &str| IkParameterConfig::Detailed {
        joint: joint.to_owned(),
        components: vec![IkComponentConfig::Rotation],
    };
    let chain = |joints: &[&str]| IkParameterConfig::Chain {
        chain: joints.iter().map(|joint| (*joint).to_owned()).collect(),
        components: vec![IkComponentConfig::Rotation],
    };
    let mut parameters = Vec::new();
    for side in ["L", "R"] {
        let leg = format!("{side}Leg");
        let knee = format!("{side}Knee");
        let foot = format!("{side}Foot");
        let arm = format!("{side}Arm");
        let elbow = format!("{side}Elbow");
        let hand = format!("{side}Hand");
        parameters.push(rotation(&leg));
        parameters.push(chain(&[&knee, &foot]));
        parameters.push(rotation(&arm));
        parameters.push(chain(&[&elbow, &hand]));
    }
    parameters
}

/// The fine body: every joint the motion touches is a parameter of its own,
/// so each ankle, wrist and inner spine joint can move again for the detail the
/// coarse chains kept rigid.
fn fine_parameters() -> Vec<IkParameterConfig> {
    let rotation = |joint: String| IkParameterConfig::Detailed {
        joint,
        components: vec![IkComponentConfig::Rotation],
    };
    let mut parameters = Vec::new();
    for side in ["L", "R"] {
        for part in ["Leg", "Knee", "Foot", "Arm", "Elbow", "Hand"] {
            parameters.push(rotation(format!("{side}{part}")));
        }
    }
    for joint in ["Hips", "Torso", "Chest", "UpChest", "Neck", "Head"] {
        parameters.push(rotation(joint.to_owned()));
    }
    parameters
}

fn body_node(
    id: String,
    input: String,
    stand: &Stand,
    parameters: Vec<IkParameterConfig>,
    targets: Vec<IkTargetConfig>,
    contacts: Contacts,
    warm_weight: f32,
) -> NodeConfig {
    let mut constraints = bone_constraints(stand);
    constraints.extend(contact_constraints(stand, contacts));
    let limits = body_limits(&parameters);
    NodeConfig::IkGeneral {
        id,
        input,
        parameters,
        targets,
        constraints,
        limits,
        bend_guides: Vec::new(),
        iterations: 2048,
        tolerance: 0.001,
        damping: 0.001,
        barrier: 0.1,
        regularization: 0.1,
        warm_start: true,
        warm_weight,
        recenter: true,
        emit: None,
    }
}

/// The coarse solve: the limbs, with fewer degrees of freedom. It carries the
/// same temporal prior as the fine layer so the folds it finds are continuous
/// across times, not a fresh answer to every frame. No contact is a constraint
/// in it: it is one node over the whole clip.
fn coarse_body(stand: &Stand, id: String, input: String) -> NodeConfig {
    body_node(
        id,
        input,
        stand,
        coarse_parameters(),
        body_targets(stand, false),
        Contacts {
            standing: false,
            fist: false,
        },
        COARSE_WARM_WEIGHT,
    )
}

/// The fine solve of one stretch: every joint free, the detail, with the
/// contacts that are in force in that stretch. The warm start stays on and
/// is also a temporal prior: the previous time's delta starts this time's solve
/// and the loss prefers this time's delta to stay near it. The body joints are
/// held to the world orientation the nodes wrote by targets, so the fine motion
/// refines the contacts and limbs rather than inventing a new trend.
fn fine_body(stand: &Stand, id: String, input: String, contacts: Contacts) -> NodeConfig {
    let mut targets = body_targets(stand, true);
    // An orientation target that names the joint itself reads the animation
    // this node is handed, and the coarse layer before it left the body where
    // the nodes put it. So this asks the fine solve to keep the authored
    // world orientation of the body while the limbs meet the contacts.
    for joint in ["Hips", "Torso", "Chest", "UpChest", "Neck", "Head"] {
        targets.push(IkTargetConfig::Orientation {
            joint: joint.to_owned(),
            orientation: OrientationConfig::Joint(joint.to_owned()),
            weight: Track::held(FINE_POSE_DRAW),
            priority: 0,
        });
    }
    body_node(
        id,
        input,
        stand,
        fine_parameters(),
        targets,
        contacts,
        FINE_WARM_WEIGHT,
    )
}
/// Where the hips are at `time`: centimetres behind and above the stand.
///
/// The crouch eases down, the push is a constant acceleration that ends with
/// the speed the flight starts with, the flight is the parabola that speed
/// draws under gravity, and the landing is a cubic that takes the speed the
/// flight ends with and comes to rest in the squat.
fn hips_path(time: f64) -> (f32, f32) {
    let seconds = |codes: f64| codes as f32 / RATE;
    let time = time as f32;
    let push = (TOE_OFF - CROUCH.1) as f32;
    let flight = (TOUCHDOWN - TOE_OFF) as f32;
    let settle = (SETTLED - TOUCHDOWN) as f32;
    let depth = crouch_depth();
    // The hips come forward over the feet as the legs extend and leave them
    // backwards: from the toe-off on they drift back at one speed.
    let drift = (LANDING_BACK - TAKEOFF_BACK) / flight;
    let landing_speed = (GRAVITY * seconds(flight as f64) - takeoff_speed()) / RATE;

    let back = if time <= CROUCH.0 as f32 {
        0.0
    } else if time <= CROUCH.1 as f32 {
        let frames = (CROUCH.1 - CROUCH.0) as f32;
        cubic(
            0.0,
            CROUCH_BACK,
            0.0,
            0.0,
            frames,
            (time - CROUCH.0 as f32) / frames,
        )
    } else if time <= TOE_OFF as f32 {
        cubic(
            CROUCH_BACK,
            TAKEOFF_BACK,
            0.0,
            drift,
            push,
            (time - CROUCH.1 as f32) / push,
        )
    } else if time <= TOUCHDOWN as f32 {
        TAKEOFF_BACK + drift * (time - TOE_OFF as f32)
    } else if time <= RISE.0 as f32 {
        cubic(
            LANDING_BACK,
            HERO_BACK,
            drift,
            0.0,
            settle,
            (time - TOUCHDOWN as f32) / settle,
        )
    } else {
        let amount = smooth((time - RISE.0 as f32) / (RISE.1 - RISE.0) as f32);
        HERO_BACK + (LANDING_BACK - HERO_BACK) * amount
    };

    let up = if time <= CROUCH.0 as f32 {
        0.0
    } else if time <= CROUCH.1 as f32 {
        let amount = smooth((time - CROUCH.0 as f32) / (CROUCH.1 - CROUCH.0) as f32);
        -depth * amount
    } else if time <= TOE_OFF as f32 {
        let amount = (time - CROUCH.1 as f32) / push;
        -depth + (TAKEOFF_GAIN + depth) * amount * amount
    } else if time <= TOUCHDOWN as f32 {
        let elapsed = (time - TOE_OFF as f32) / RATE;
        TAKEOFF_GAIN + takeoff_speed() * elapsed - 0.5 * GRAVITY * elapsed * elapsed
    } else if time <= RISE.0 as f32 {
        cubic(
            -LAND_DROP,
            -HERO_DEPTH,
            -landing_speed,
            0.0,
            settle,
            (time - TOUCHDOWN as f32) / settle,
        )
    } else {
        let amount = smooth((time - RISE.0 as f32) / (RISE.1 - RISE.0) as f32);
        -HERO_DEPTH * (1.0 - amount)
    };
    (back, up)
}

/// The speed the hips leave the ground with, in centimetres a second: the one
/// that carries them from the takeoff height to the landing height in the time
/// the flight lasts.
fn takeoff_speed() -> f32 {
    let flight = (TOUCHDOWN - TOE_OFF) as f32 / RATE;
    (0.5 * GRAVITY * flight * flight - TAKEOFF_GAIN - LAND_DROP) / flight
}

/// How far the hips sink before the push: the depth the push's constant
/// acceleration has to start from to end at the speed the flight starts with.
fn crouch_depth() -> f32 {
    let push = (TOE_OFF - CROUCH.1) as f32 / RATE;
    takeoff_speed() * push * 0.5 - TAKEOFF_GAIN
}

/// A cubic from `from` to `to` over `frames` frames, with the slopes
/// `from_slope` and `to_slope` per frame at its ends.
fn cubic(from: f32, to: f32, from_slope: f32, to_slope: f32, frames: f32, amount: f32) -> f32 {
    let amount = amount.clamp(0.0, 1.0);
    let (squared, cubed) = (amount * amount, amount * amount * amount);
    (2.0 * cubed - 3.0 * squared + 1.0) * from
        + (cubed - 2.0 * squared + amount) * frames * from_slope
        + (3.0 * squared - 2.0 * cubed) * to
        + (cubed - squared) * frames * to_slope
}

/// A track with a key at every time the graph samples, the value a function of
/// the time.
fn every_time<V: Curve>(value: impl Fn(f64) -> V) -> Track<V> {
    Track::through(
        (FIRST as i64..=LAST as i64)
            .map(|time| (time as f64, value(time as f64)))
            .collect::<Vec<_>>(),
    )
}

/// A value keyed at times, read on the curve through its keys and held outside
/// them.
fn keyed(keys: &[(f64, f32)], time: f64) -> f32 {
    Track::through(keys.to_vec()).at(time)
}

/// Read the authored file back and say what it does: how high the hips go, how
/// far the knees bend, whether the planted feet stay where they were put, how
/// high the toes clear the ground in the air, how low the fist comes, and
/// where the solve pushed a joint past the room its soft limit gives it.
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
    let landing = stand.landing[LEFT];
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
        Measure::Distance {
            joint: "LFoot".to_owned(),
            to: stand.ankle[LEFT].to_array(),
        },
        Measure::Distance {
            joint: "LFoot".to_owned(),
            to: landing.to_array(),
        },
        Measure::Height {
            joint: "LTip".to_owned(),
            ground,
        },
        Measure::Height {
            joint: "RHand".to_owned(),
            ground,
        },
    ];
    let times = (FIRST as i64..=LAST as i64)
        .map(|time| time as f64)
        .collect::<Vec<_>>();
    let measurements = measures
        .iter()
        .map(|wanted| measure(&rig, &animation, wanted, &times))
        .collect::<Result<Vec<_>, _>>()?;
    let value = |index: usize, row: usize| measurements[index].samples[row].1;

    println!(" time    hips  knee L  knee R  slip L  land L   toe L  hand R");
    for (row, time) in times.iter().enumerate() {
        if row % 2 != 0 {
            continue;
        }
        let planted = *time <= ROLL.0 - 1.0;
        let landed = *time >= TOUCHDOWN;
        println!(
            "{time:5.0} {:7.1} {:7.1} {:7.1} {:>7} {:>7} {:7.1} {:7.1}",
            value(0, row),
            180.0 - value(1, row),
            180.0 - value(2, row),
            if planted {
                format!("{:.3}", value(3, row))
            } else {
                "-".to_owned()
            },
            if landed {
                format!("{:.3}", value(4, row))
            } else {
                "-".to_owned()
            },
            value(5, row),
            value(6, row),
        );
    }

    let rows = |wanted: &dyn Fn(f64) -> bool| {
        times
            .iter()
            .enumerate()
            .filter(|(_, time)| wanted(**time))
            .map(|(row, _)| row)
            .collect::<Vec<_>>()
    };
    let worst = |index: usize, rows: &[usize]| {
        rows.iter()
            .map(|row| value(index, *row))
            .fold(0.0_f32, f32::max)
    };
    let peak = rows(&|_| true)
        .into_iter()
        .max_by(|left, right| value(0, *left).total_cmp(&value(0, *right)))
        .unwrap_or_default();
    let in_air = rows(&|time| time > TOE_OFF && time < TOUCHDOWN);
    let at_hero = rows(&|time| (time - SETTLED - 4.0).abs() < 0.5);
    println!(
        "the hips peak at {:.1} cm above the ground at time {}; the toes clear it by {:.1} cm at least in the air",
        value(0, peak),
        times[peak],
        in_air
            .iter()
            .map(|row| value(5, *row))
            .fold(f32::INFINITY, f32::min),
    );
    println!(
        "the planted ankle slips {:.4} cm at most before the jump and {:.4} cm after it; the fist is {:.1} cm above the ground in the landing",
        worst(3, &rows(&|time| time <= ROLL.0 - 1.0)),
        worst(4, &rows(&|time| time >= TOUCHDOWN)),
        value(6, at_hero[0]),
    );

    println!(" joint    swing of its limit         twist of its limit");
    let mut broken = Vec::new();
    for (name, limit) in LIMIT_ROOMS {
        let Some(joint) = rig.joint(name) else {
            continue;
        };
        let mut swing = (0.0_f32, 0.0_f64);
        let mut twist = (0.0_f32, 0.0_f32);
        for time in FIRST as i64..=LAST as i64 {
            let pose = scene.evaluate(skeleton, time as f64);
            let axis = match limit.axis {
                Some(axis) => Vec3::from_array(axis),
                None => rig.twist_axis(joint, &pose.local, &pose.world),
            };
            let change =
                quat(rig.rest(joint).rotation).conjugate() * quat(pose.local[joint].rotation);
            let split = swing_twist(change, axis);
            if split.swing > swing.0 {
                swing = (split.swing, time as f64);
            }
            twist.0 = twist.0.min(split.twist);
            twist.1 = twist.1.max(split.twist);
        }
        println!(
            " {name:8} {:6.3} of {:>8} at {:3}   {:6.3}..{:6.3} of {:6.3}..{:6.3}",
            swing.0,
            limit
                .swing
                .map(|limit| format!("{limit:.3}"))
                .unwrap_or_else(|| "-".to_owned()),
            swing.1,
            twist.0,
            twist.1,
            limit.twist.0,
            limit.twist.1,
        );
        // What the bound could not keep: how far past it the solve went, and
        // which joint it went past on.
        if let Some(limit) = limit.swing {
            if swing.0 - limit > BREACH {
                broken.push(format!(
                    "{name}'s swing is {:.3} rad, {:.3} rad past its limit of {limit:.3} at time {}",
                    swing.0,
                    swing.0 - limit,
                    swing.1
                ));
            }
        }
        if limit.twist.0 - twist.0 > BREACH {
            broken.push(format!(
                "{name}'s twist reaches {:.3} rad, {:.3} rad below its limit of {:.3}",
                twist.0,
                limit.twist.0 - twist.0,
                limit.twist.0
            ));
        }
        if twist.1 - limit.twist.1 > BREACH {
            broken.push(format!(
                "{name}'s twist reaches {:.3} rad, {:.3} rad above its limit of {:.3}",
                twist.1,
                twist.1 - limit.twist.1,
                limit.twist.1
            ));
        }
    }
    for breach in &broken {
        println!("  {breach}");
    }
    if broken.is_empty() {
        println!("  every joint the solve moves stayed inside its limit");
    } else {
        println!("  the limits past {BREACH:.3} rad are named above");
    }
    Ok(())
}

fn horizontal(vector: Vec3) -> Vec3 {
    Vec3::new(vector.x, vector.y, 0.0).normalize()
}

/// A share of the way from nothing to everything, eased at both ends.
fn smooth(amount: f32) -> f32 {
    let amount = amount.clamp(0.0, 1.0);
    amount * amount * (3.0 - 2.0 * amount)
}

/// The axis a heel lifts about: the character's lateral axis, the way round
/// that carries what is behind the foot upwards.
fn heel_axis(frame: &Frame) -> Vec3 {
    if frame.left.cross(-frame.forward).z > 0.0 {
        frame.left
    } else {
        -frame.left
    }
}

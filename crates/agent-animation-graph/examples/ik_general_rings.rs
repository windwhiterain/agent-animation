//! A character hangs by both hands from two rings and swings its legs fore and
//! aft, as two levels of priority: the hands on the rings above the swing.
//!
//! ```text
//! cargo run --release -p agent-animation-graph --example ik_general_rings -- [source.usdc] [output.usdc] [--json]
//! ```
//!
//! The rings are two fixed points in the world, each as far above a shoulder as
//! the arm reaches (a little short of it, so the arm has room to bend). The body
//! is lifted so its feet hang clear of the ground, and one `ik_general` node
//! carries the whole pose as a hierarchy of two levels:
//!
//! - **priority 1, the top: the hands on the rings and the joints' own room.**
//!   Each wrist is drawn to its ring by a position target, and the swing-twist
//!   bounds are held at the same level. That level is solved first — the arms
//!   go up and the body hangs from the rings — and what it reached is held for
//!   the level below: the wrists stay where that level left them as a
//!   constraint the solve meets within `tolerance` or fails on.
//! - **priority 0, below it: the swing.** Each ankle is drawn to a target
//!   joint (`Swing_L`, `Swing_R`) on a second skeleton imported from
//!   `examples/swing_targets.usda` and merged into the character's skeleton.
//!   That skeleton's animation holds the swing curve, so the curve lives in
//!   the asset rather than in the graph. What holds the body is the rings: a
//!   wrist on a ring, the arm, the torso, the leg — the chain from a ring to
//!   an ankle is at most `chain` long, and the swing line leaves that reach at
//!   its ends. There the ankle falls short. The shortfall is the ankle's
//!   residual; the wrists stay on the rings to the tolerance.
//!
//! At one priority the same pull would split between the two: with the same
//! targets and weights all at 0, the hands come 4.98 and 4.40 cm off their
//! rings at the forward end and the feet are 6.70 and 6.65 cm short there.
//! With the levels the hands stay on the rings to 0.011 cm over the clip and
//! the feet take the whole shortfall — 9.9 cm at the forward end, 12.0 cm at
//! the backward one.
//!
//! The example prints, frame by frame, the swing's offset, what each foot came
//! short by, the hands' worst residual and the worst constraint residual; then
//! it bakes the keys into a copy of the source, which is never written to.

use agent_animation::MainAxes;
use agent_animation_graph::{
    AnchorConfig, GraphConfig, IkComponentConfig, IkConstraintConfig, IkLimitConfig,
    IkParameterConfig, IkTargetConfig, NodeConfig, ResidualKind, Rig, Times, Track,
    animated_skeleton, bake,
};
use agent_usd::{CharacterScene, Stage};
use glam::Vec3;

/// The first and last time code of the authored clip.
const FIRST: f64 = 101.0;
const LAST: f64 = 182.0;

/// How far the body is lifted so the feet hang clear of the ground, in cm.
const LIFT: f32 = 60.0;
/// Where a ring sits above its shoulder, as a fraction of the arm's length:
/// short of the whole reach, so the arm has room to bend.
const RING: f32 = 0.97;
/// How far either side of straight down the swing line goes, in cm: the curve
/// is in `examples/swing_targets.usda` and the report prints what it came to.
const SWING: f32 = 50.0;

/// The asset that holds the swing curve on two target joints.
const SWING_ASSET: &str = "examples/swing_targets.usda";

/// How hard a level's targets are drawn: within a level that is the one
/// weighted loss, so it decides what a level pays for with what.
const HAND_DRAW: f32 = 10.0;
const FOOT_DRAW: f32 = 10.0;

/// The levels: the hands on the rings above the swing.
const HANDS: u32 = 1;
const FEET: u32 = 0;

const LEFT: usize = 0;
const RIGHT: usize = 1;

/// What a joint the solve moves is bounded to: the axis the joint twists about
/// (its own hinge for a knee and an elbow, its stick otherwise), the cone the
/// swing may open to and the range the twist may take.
#[derive(Clone, Copy)]
struct Limit {
    axis: Option<[f32; 3]>,
    swing: Option<f32>,
    twist: (f32, f32),
}

const HINGE: [f32; 3] = [1.0, 0.0, 0.0];

/// The joints the solve moves, each held to its own room. A shoulder held
/// overhead is at the end of its swing, so the arms are given more than the
/// half turn they need.
const LIMIT_ROOMS: &[(&str, Limit)] = &[
    (
        "Hips",
        Limit {
            axis: None,
            swing: Some(2.4),
            twist: (-3.2, 3.2),
        },
    ),
    (
        "LArm",
        Limit {
            axis: None,
            swing: Some(3.4),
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
        "RArm",
        Limit {
            axis: None,
            swing: Some(3.4),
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
];

/// Where the body hangs and where the rings are: everything the graph's
/// configuration needs that has to be read from the character asset.
struct Body {
    /// Where the hips are lifted to.
    hips: Vec3,
    /// Where each ring is, and the longest the chain from it to an ankle can
    /// be: wrist to ring, shoulder, hip joint, ankle, all in a line.
    ring: [Vec3; 2],
    chain: [f32; 2],
    /// Every joint that has a parent: the bones the solve keeps rigid.
    bones: Vec<String>,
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
        .unwrap_or_else(|| ".dev/HumanFemale.ik_general_rings.usdc".to_owned());

    let stage = Stage::open(&source)?;
    let scene = CharacterScene::import(&stage)?;
    let skeleton = animated_skeleton(&scene).ok_or("the asset has no animated skeleton")?;
    let body = Body::new(&scene, skeleton);
    let config = graph(&body, &source);
    if json {
        println!("{}", config.to_json()?);
        return Ok(());
    }

    println!(
        "rings at ({:.1}, {:.1}, {:.1}) and ({:.1}, {:.1}, {:.1}); the chain from a ring to an ankle reaches {:.1} cm on the left, {:.1} on the right",
        body.ring[LEFT].x,
        body.ring[LEFT].y,
        body.ring[LEFT].z,
        body.ring[RIGHT].x,
        body.ring[RIGHT].y,
        body.ring[RIGHT].z,
        body.chain[LEFT],
        body.chain[RIGHT],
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

    report_swing(stack.rig(), &body, &stack)?;
    Ok(())
}

impl Body {
    fn new(scene: &CharacterScene, skeleton: usize) -> Self {
        let definition = &scene.skeletons[skeleton];
        let pose = scene.evaluate(skeleton, FIRST);
        let at = |name: &str| {
            let index = definition
                .joint_index(name)
                .unwrap_or_else(|| panic!("the skeleton has no joint {name}"));
            pose.world[index].w_axis.truncate()
        };
        let up = Vec3::Z;
        let lift = up * LIFT;
        let hips = at("Hips") + lift;

        let mut ring = [Vec3::ZERO; 2];
        let mut chain = [0.0_f32; 2];
        for side in [LEFT, RIGHT] {
            let names = [
                ["LArm", "LElbow", "LHand", "LLeg", "LKnee", "LFoot"],
                ["RArm", "RElbow", "RHand", "RLeg", "RKnee", "RFoot"],
            ][side];
            let (arm, elbow, wrist, hip_joint, knee, ankle) = (
                at(names[0]) + lift,
                at(names[1]) + lift,
                at(names[2]) + lift,
                at(names[3]) + lift,
                at(names[4]) + lift,
                at(names[5]) + lift,
            );
            let reach = (elbow - arm).length() + (wrist - elbow).length();
            let leg = (knee - hip_joint).length() + (ankle - knee).length();
            ring[side] = arm + up * (RING * reach);
            chain[side] = reach + (hip_joint - arm).length() + leg;
        }
        Self {
            hips,
            ring,
            chain,
            bones: definition
                .joints
                .iter()
                .zip(&definition.parents)
                .filter(|(_, parent)| **parent >= 0)
                .map(|(name, _)| name.clone())
                .collect(),
        }
    }

    /// How far into the swing `time` is: zero straight down, ±1 at its ends.
    fn swing(&self, time: f64) -> f32 {
        let phase = std::f32::consts::TAU * ((time - FIRST) as f32) / ((LAST - FIRST) as f32);
        phase.sin()
    }
}

/// The rings and the swing as a graph: a frozen pose lifted clear of the
/// ground, and one solve with the hands above the feet.
fn graph(body: &Body, source: &str) -> GraphConfig {
    let mut parameters = vec![IkParameterConfig::Joint("Hips".to_owned())];
    for name in [
        "LArm", "LElbow", "LHand", "RArm", "RElbow", "RHand", "LLeg", "LKnee", "LFoot", "RLeg",
        "RKnee", "RFoot",
    ] {
        parameters.push(IkParameterConfig::Detailed {
            joint: name.to_owned(),
            components: vec![IkComponentConfig::Rotation],
        });
    }

    let mut targets = Vec::new();
    // The top level: each wrist on its ring.
    for side in [LEFT, RIGHT] {
        targets.push(IkTargetConfig::Position {
            joint: ["LHand", "RHand"][side].to_owned(),
            position: AnchorConfig::Point(body.ring[side].to_array()),
            weight: Track::held(HAND_DRAW),
            priority: HANDS,
        });
    }
    // The level below: each ankle drawn to its swing target joint, whose
    // curve comes from the imported swing skeleton's animation.
    for side in [LEFT, RIGHT] {
        targets.push(IkTargetConfig::Position {
            joint: ["LFoot", "RFoot"][side].to_owned(),
            position: AnchorConfig::Joint(["Swing_L", "Swing_R"][side].to_owned()),
            weight: Track::held(FOOT_DRAW),
            priority: FEET,
        });
    }

    // Every bone is a constraint: a joint whose offset from its parent is not
    // the one the animation gives it is a joint off its bone, and the solve
    // says which and by how far instead of drawing a limb that is not rigid.
    let constraints = body
        .bones
        .iter()
        .map(|name| IkConstraintConfig::Bone {
            joint: name.clone(),
        })
        .collect();

    // The joints' own room, at the level of the hands: a joint keeps its bounds
    // before the swing is considered.
    let limits = LIMIT_ROOMS
        .iter()
        .map(|(name, limit)| IkLimitConfig::SwingTwist {
            joint: (*name).to_owned(),
            axis: limit.axis.map(|axis| axis.map(f64::from)),
            swing: limit.swing.map(f64::from),
            twist: Some((f64::from(limit.twist.0), f64::from(limit.twist.1))),
            weight: None,
            priority: HANDS,
        })
        .collect();

    GraphConfig {
        times: Times {
            start: Some(FIRST),
            end: Some(LAST),
            step: Some(1.0),
        },
        nodes: vec![
            NodeConfig::Import {
                id: "char".to_owned(),
                asset: source.to_owned(),
                skeleton: None,
            },
            NodeConfig::Import {
                id: "swing".to_owned(),
                asset: SWING_ASSET.to_owned(),
                skeleton: None,
            },
            NodeConfig::Freeze {
                id: "freeze".to_owned(),
                input: "char".to_owned(),
                at: FIRST,
            },
            NodeConfig::Move {
                id: "lift".to_owned(),
                input: "freeze".to_owned(),
                joint: "Hips".to_owned(),
                to: Some(body.hips.to_array()),
                by: None,
                emit: None,
            },
            NodeConfig::Merge {
                id: "rig".to_owned(),
                inputs: vec!["lift".to_owned(), "swing".to_owned()],
            },
            NodeConfig::IkGeneral {
                id: "solve".to_owned(),
                input: "rig".to_owned(),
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
                warm_weight: 100.0,
                recenter: true,
                emit: None,
            },
        ],
    }
}

/// What a frame of the swing came to: the feet's shortfall against the hands'
/// residual and the constraints'.
fn report_swing(
    rig: &Rig,
    body: &Body,
    stack: &agent_animation_graph::Stack,
) -> Result<(), Box<dyn std::error::Error>> {
    let layer = stack.layers().last().ok_or("the graph composed no layer")?;
    let hand = [
        rig.joint("LHand").unwrap_or(0),
        rig.joint("RHand").unwrap_or(0),
    ];
    let foot = [
        rig.joint("LFoot").unwrap_or(0),
        rig.joint("RFoot").unwrap_or(0),
    ];
    let at = |time: f64| {
        move |joint: usize, kind: ResidualKind| -> f64 {
            layer
                .residuals
                .iter()
                .filter(|residual| {
                    (residual.time - time).abs() < 1.0e-9
                        && residual.joint == joint
                        && residual.kind == kind
                })
                .map(|residual| residual.error)
                .fold(0.0, f64::max)
        }
    };
    println!(" time   swing    LFoot    RFoot    hands  constraint");
    let mut worst_hands = 0.0_f64;
    let mut worst_feet = (0.0_f64, 0.0_f64);
    let mut worst_constraint = 0.0_f64;
    for time in (FIRST as i64..=LAST as i64).map(|time| time as f64) {
        let error = at(time);
        let hands = hand
            .iter()
            .map(|&joint| error(joint, ResidualKind::PositionTarget))
            .fold(0.0_f64, f64::max);
        let feet = foot.map(|joint| error(joint, ResidualKind::PositionTarget));
        let constraint = layer
            .residuals
            .iter()
            .filter(|residual| {
                (residual.time - time).abs() < 1.0e-9
                    && matches!(
                        residual.kind,
                        ResidualKind::PositionConstraint
                            | ResidualKind::OrientationConstraint
                            | ResidualKind::Bone
                    )
            })
            .map(|residual| residual.error)
            .fold(0.0_f64, f64::max);
        worst_hands = worst_hands.max(hands);
        worst_constraint = worst_constraint.max(constraint);
        for &shortfall in &feet {
            if shortfall > worst_feet.0 {
                worst_feet = (shortfall, time);
            }
        }
        println!(
            "{time:5.0} {:7.1} {:8.3} {:8.3} {:8.4} {:10.4}",
            SWING * body.swing(time),
            feet[LEFT],
            feet[RIGHT],
            hands,
            constraint
        );
    }
    println!(
        "the hands stayed on the rings to {worst_hands:.4} cm, the constraints to {worst_constraint:.4} cm; the feet were {:.2} cm short at worst, at time {:.0}",
        worst_feet.0, worst_feet.1
    );
    Ok(())
}

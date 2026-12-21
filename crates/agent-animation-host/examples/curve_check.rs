//! Offscreen check: the viewport with one joint's {T, R} curves on screen.
//!
//! ```text
//! cargo run -p agent-animation-host --example curve_check
//! cargo run -p agent-animation-host --example curve_check -- examples/HumanFemale.walk.usdc Hips/LLeg/LKnee
//! ```
//!
//! Writes `.dev/curve_<joint>.png`, `.dev/curve_<joint>_node.png` and
//! `.dev/curve_<joint>_time.png` per joint: the joint's curves with every node,
//! then with the tenth translation key snapped, so its controller's handle is
//! drawn too, then with the time curves' control points on screen and one of
//! them snapped on its clock. The joint is put on screen the way the viewport
//! does it — a press on its switch — so what is rendered is the host's own
//! frame, not a reconstruction of it.

use agent_animation_host::{AnimationApp, ViewportApp};
use agent_editor::{Hit, InputEvent, PointId, PointerButton};
use agent_renderer::WgpuRenderer;
use glam::{Mat4, Vec3};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 720;

const JOINTS: [&str; 2] = [
    "Hips/LLeg/LKnee",
    "Hips/Torso/Chest/UpChest/LShldr/LArm/LElbow/LHand",
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let path = arguments
        .next()
        .unwrap_or_else(|| "examples/HumanFemale.walk.usdc".to_owned());
    let named = arguments.collect::<Vec<_>>();
    let joints = if named.is_empty() {
        JOINTS.map(str::to_owned).to_vec()
    } else {
        named
    };

    let mut renderer = pollster::block_on(WgpuRenderer::new())?;
    let mut app = AnimationApp::new(&path, false)?;
    for name in &joints {
        let Some(joint) = app
            .character()
            .skeletons()
            .first()
            .and_then(|skeleton| skeleton.joint_index(name))
        else {
            eprintln!("no joint {name:?} in {}", app.character().source());
            continue;
        };
        let short = name.rsplit('/').next().unwrap_or(name);

        // The joint's switch is drawn on the joint itself: pick what is there,
        // then press — the click that puts the joint's key points on screen,
        // the way a hand does it.
        let point = PointId::new(joint as u32 + 1);
        let position = app
            .editor()
            .root()
            .and_then(|root| root.find(point))
            .map(|point| point.position.translation)
            .unwrap_or(Vec3::ZERO);
        let (x, y) = screen_of(app.view(), position, WIDTH, HEIGHT);
        let (switch_x, switch_y) = (x.round(), y.round());
        let hit = app.pick_at(&mut renderer, switch_x as u32, switch_y as u32)?;
        println!("{name}: the switch at ({switch_x}, {switch_y}) picks {hit:?}");
        assert_eq!(
            hit,
            Some(Hit::Switch(point)),
            "the switch is its own target, not the point"
        );
        for pressed in [true, false] {
            app.on_input(InputEvent::PointerButton {
                button: PointerButton::Primary,
                pressed,
            });
        }
        app.prepare_frame();
        assert!(
            app.character().open_joints().contains(&joint),
            "the switch's click put the joint's points on screen"
        );
        println!(
            "{name}: joints on screen {:?}",
            app.character().open_joints()
        );
        let Some(curves) = app.character().curves_of(joint) else {
            eprintln!("{name}: no curves on screen");
            continue;
        };
        println!(
            "{name}: T {} points, R {} points, twist {} points, {} key points, {} rotation keys, {} time control points, {} editor points",
            curves.translation.points.len(),
            curves.rotation.points.len(),
            curves.twist.points.len(),
            curves.nodes.len(),
            curves.markers.len(),
            curves.time_nodes.len(),
            point_count(&app),
        );
        let output = format!(".dev/curve_{short}.png");
        write_png(&mut renderer, &app, &output)?;

        // Snap a node: the editor draws its controller's handle.
        let Some(node) = app
            .character()
            .curves_of(joint)
            .and_then(|curves| curves.nodes.get(10))
            .map(|node| node.point.id)
        else {
            continue;
        };
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(node)));
        app.prepare_frame();
        let output = format!(".dev/curve_{short}_node.png");
        write_png(&mut renderer, &app, &output)?;

        // The switch's second group of points: the time curves' control
        // points. Turn the switch to them the way `Tab` does, snap one and
        // turn it to its clock, so the R1 gizmo is drawn.
        let Some(time_point) = app
            .character()
            .curves_of(joint)
            .and_then(|curves| curves.time_nodes.get(10))
            .map(|node| node.point.id)
        else {
            continue;
        };
        if let Some(group) = app
            .editor_mut()
            .groups_mut()
            .iter_mut()
            .find(|group| group.id == point)
        {
            group.current = agent_editor::Index::new(1);
        }
        // A press on nothing asks the app for a refresh of its groups; the
        // switch stays on the group of points it was turned to.
        app.editor_mut().interaction_mut().set_snapped(None);
        for pressed in [true, false] {
            app.on_input(InputEvent::PointerButton {
                button: PointerButton::Primary,
                pressed,
            });
        }
        if let Some(point) = app.editor_mut().find_point_mut(time_point) {
            point.current_controller = agent_editor::Index::new(1);
        }
        app.editor_mut()
            .interaction_mut()
            .set_snapped(Some(Hit::Point(time_point)));
        app.prepare_frame();
        let held = app
            .editor()
            .groups()
            .iter()
            .find(|group| group.id == point)
            .map(|group| group.visible().len())
            .unwrap_or(0);
        println!("{name}: {held} time control points on screen, clock on {time_point:?}");
        let output = format!(".dev/curve_{short}_time.png");
        write_png(&mut renderer, &app, &output)?;
    }
    Ok(())
}

fn screen_of(view: agent_editor::View, point: Vec3, width: u32, height: u32) -> (f32, f32) {
    let clip = Mat4::from_cols_array(&view.view_projection) * point.extend(1.0);
    let w = clip.w.abs().max(1.0e-6);
    (
        (clip.x / w * 0.5 + 0.5) * width as f32,
        (0.5 - clip.y / w * 0.5) * height as f32,
    )
}

fn write_png(
    renderer: &mut WgpuRenderer,
    app: &AnimationApp,
    output: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let png = renderer.render_png(app.graph(), app.resources(), WIDTH, HEIGHT)?;
    if let Some(directory) = std::path::Path::new(output).parent() {
        std::fs::create_dir_all(directory)?;
    }
    std::fs::write(output, png)?;
    let sync = renderer.last_buffer_sync();
    println!(
        "  wrote {output}: buffers recreated {} / rewritten {}",
        sync.recreated, sync.rewritten
    );
    Ok(())
}

fn point_count(app: &AnimationApp) -> usize {
    let tree = app.editor().root().map(count_point).unwrap_or(0);
    let held: usize = app
        .editor()
        .groups()
        .iter()
        .map(|group| group.visible().iter().map(count_point).sum::<usize>())
        .sum();
    tree + held
}

fn count_point(point: &agent_editor::Point) -> usize {
    1 + point.children.iter().map(count_point).sum::<usize>()
}

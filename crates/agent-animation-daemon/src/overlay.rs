//! The render overlays an agent can ask for: the skeleton's topology
//! (`skeleton`) and a joint's trajectory curves (`curves`).
//!
//! The drawing is `agent_animation_render`'s shared layers — the same
//! [`BoneLines`](agent_animation_render::BoneLines) and
//! [`CurveLines`](agent_animation_render::CurveLines) the interactive viewport
//! draws — so this module only reads the command arguments into a
//! [`BoneStyle`] / [`CurvesOption`] and describes them back.

use agent_animation_render::{BoneStyle, CurveStyle};
use serde_json::{Value, json};

use crate::args::Args;

/// The `curves` argument: which joints' trajectory curves to draw, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct CurvesOption {
    /// Joint names to draw; empty draws every joint of the skeleton.
    pub joints: Vec<String>,
    /// Skeleton whose clip's curves to draw; `None` keeps the character's
    /// selected skeleton.
    pub skeleton: Option<String>,
    pub style: CurveStyle,
}

const BONE_OPTIONS: &[&str] = &[
    "lines",
    "dots",
    "color",
    "width",
    "radius",
    "alpha",
    "joints",
    "skeletons",
    "skeleton",
];

const CURVE_OPTIONS: &[&str] = &[
    "joints",
    "skeleton",
    "skeletons",
    "translation",
    "rotation",
    "twist",
    "markers",
    "nodes",
    "time_nodes",
    "width",
    "node_radius",
    "alpha",
];

/// A boolean/off word, or a name that selects joints.
fn off_or_all(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "" | "false" | "0" | "off" | "none" => Some(false),
        "true" | "1" | "on" | "all" => Some(true),
        _ => None,
    }
}

/// A list argument read as joint names, the same way `joints` is.
fn joint_list(value: &Value) -> Result<Vec<String>, String> {
    Args::parse(Some(json!({"joints": value.clone()}))).and_then(|args| args.strings("joints"))
}

/// Read the `skeleton` argument: `None` when absent or off. Like `curves`,
/// `true` draws every bone, a name or list of names draws those joints'
/// topology, and an object sets the joints, skeletons and style.
pub fn parse_skeleton(args: &Args) -> Result<Option<BoneStyle>, String> {
    let Some(value) = args.get("skeleton") else {
        return Ok(None);
    };
    match value {
        Value::Null => Ok(None),
        Value::Bool(false) => Ok(None),
        Value::Bool(true) => Ok(Some(BoneStyle::default())),
        Value::Number(number) => {
            if number.as_f64() == Some(0.0) {
                Ok(None)
            } else {
                Ok(Some(BoneStyle::default()))
            }
        }
        Value::String(text) => match off_or_all(text) {
            Some(false) => Ok(None),
            Some(true) => Ok(Some(BoneStyle::default())),
            None => Ok(Some(BoneStyle {
                joints: vec![text.trim().to_owned()],
                ..BoneStyle::default()
            })),
        },
        Value::Array(_) => Ok(Some(BoneStyle {
            joints: joint_list(value)?,
            ..BoneStyle::default()
        })),
        Value::Object(map) => {
            if let Some(key) = map.keys().find(|key| !BONE_OPTIONS.contains(&key.as_str())) {
                return Err(format!(
                    "skeleton has no option {key}; options are {}",
                    BONE_OPTIONS.join(", ")
                ));
            }
            let options = Args::parse(Some(value.clone()))?;
            let mut style = BoneStyle::default();
            if let Some(value) = options.get("lines") {
                style.lines = parse_bool(value, "skeleton.lines")?;
            }
            if let Some(value) = options.get("dots") {
                style.dots = parse_bool(value, "skeleton.dots")?;
            }
            let mut alpha = style.color[3];
            if let Some(color) = options.get("color") {
                style.color = parse_color(color)?;
            }
            if let Some(width) = options.f32("width")? {
                if !(width.is_finite() && width > 0.0) {
                    return Err("skeleton.width must be a positive number of pixels".into());
                }
                style.width = width;
            }
            if let Some(radius) = options.f32("radius")? {
                if !(radius.is_finite() && radius > 0.0) {
                    return Err("skeleton.radius must be a positive number of pixels".into());
                }
                style.radius = radius;
            }
            if let Some(value) = options.f32("alpha")? {
                if !(value.is_finite() && (0.0..=1.0).contains(&value)) {
                    return Err("skeleton.alpha must be between 0 and 1".into());
                }
                alpha = value;
            }
            style.color[3] = alpha;
            style.joints = options.strings("joints")?;
            let mut skeletons = options.strings("skeletons")?;
            skeletons.extend(options.strings("skeleton")?);
            style.skeletons = skeletons;
            Ok(Some(style))
        }
    }
}

/// The bone style as the command reports it back.
pub fn describe_skeleton(style: &BoneStyle) -> Value {
    let rgb = [
        (style.color[0] * 255.0).round().clamp(0.0, 255.0) as u8,
        (style.color[1] * 255.0).round().clamp(0.0, 255.0) as u8,
        (style.color[2] * 255.0).round().clamp(0.0, 255.0) as u8,
    ];
    let mut value = json!({
        "lines": style.lines,
        "dots": style.dots,
        "color": format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
        "width": rounded(style.width),
        "radius": rounded(style.radius),
        "alpha": rounded(style.color[3]),
    });
    if !style.joints.is_empty() {
        value["joints"] = json!(style.joints);
    }
    if !style.skeletons.is_empty() {
        value["skeletons"] = json!(style.skeletons);
    }
    value
}

/// Read the `curves` argument: `None` when absent or off. `true` draws every
/// joint's curves; a list of names (or one name) draws those joints; an object
/// sets the joints, skeleton and which components are drawn.
pub fn parse_curves(args: &Args) -> Result<Option<CurvesOption>, String> {
    let Some(value) = args.get("curves") else {
        return Ok(None);
    };
    match value {
        Value::Null => Ok(None),
        Value::Bool(false) => Ok(None),
        Value::Bool(true) => Ok(Some(CurvesOption {
            joints: Vec::new(),
            skeleton: None,
            style: CurveStyle::default(),
        })),
        Value::Number(number) => {
            if number.as_f64() == Some(0.0) {
                Ok(None)
            } else {
                Ok(Some(CurvesOption {
                    joints: Vec::new(),
                    skeleton: None,
                    style: CurveStyle::default(),
                }))
            }
        }
        Value::String(text) => match off_or_all(text) {
            Some(false) => Ok(None),
            Some(true) => Ok(Some(CurvesOption {
                joints: Vec::new(),
                skeleton: None,
                style: CurveStyle::default(),
            })),
            None => Ok(Some(CurvesOption {
                joints: vec![text.trim().to_owned()],
                skeleton: None,
                style: CurveStyle::default(),
            })),
        },
        Value::Array(_) => Ok(Some(CurvesOption {
            joints: joint_list(value)?,
            skeleton: None,
            style: CurveStyle::default(),
        })),
        Value::Object(map) => {
            if let Some(key) = map.keys().find(|key| !CURVE_OPTIONS.contains(&key.as_str())) {
                return Err(format!(
                    "curves has no option {key}; options are {}",
                    CURVE_OPTIONS.join(", ")
                ));
            }
            let options = Args::parse(Some(value.clone()))?;
            let mut style = CurveStyle::default();
            for (name, field) in [
                ("translation", "curves.translation"),
                ("rotation", "curves.rotation"),
                ("twist", "curves.twist"),
                ("markers", "curves.markers"),
                ("nodes", "curves.nodes"),
                ("time_nodes", "curves.time_nodes"),
            ] {
                if let Some(value) = options.get(name) {
                    let flag = parse_bool(value, field)?;
                    match name {
                        "translation" => style.translation = flag,
                        "rotation" => style.rotation = flag,
                        "twist" => style.twist = flag,
                        "markers" => style.markers = flag,
                        "nodes" => style.nodes = flag,
                        _ => style.time_nodes = flag,
                    }
                }
            }
            if let Some(width) = options.f32("width")? {
                if !(width.is_finite() && width > 0.0) {
                    return Err("curves.width must be a positive number of pixels".into());
                }
                style.width = width;
            }
            if let Some(radius) = options.f32("node_radius")? {
                if !(radius.is_finite() && radius > 0.0) {
                    return Err("curves.node_radius must be a positive number of pixels".into());
                }
                style.node_radius = radius;
            }
            if let Some(alpha) = options.f32("alpha")? {
                if !(alpha.is_finite() && (0.0..=1.0).contains(&alpha)) {
                    return Err("curves.alpha must be between 0 and 1".into());
                }
                style.alpha = alpha;
            }
            let mut skeletons = options.strings("skeletons")?;
            skeletons.extend(options.strings("skeleton")?);
            skeletons.sort();
            skeletons.dedup();
            let skeleton = match skeletons.len() {
                0 => None,
                1 => skeletons.into_iter().next(),
                _ => {
                    return Err(
                        "curves draws one skeleton's curves at a time; give one skeleton".into()
                    );
                }
            };
            Ok(Some(CurvesOption {
                joints: options.strings("joints")?,
                skeleton,
                style,
            }))
        }
    }
}

/// The curve option as the command reports it back.
pub fn describe_curves(option: &CurvesOption) -> Value {
    let style = &option.style;
    let mut value = json!({
        "translation": style.translation,
        "rotation": style.rotation,
        "twist": style.twist,
        "markers": style.markers,
        "nodes": style.nodes,
        "time_nodes": style.time_nodes,
        "width": rounded(style.width),
        "node_radius": rounded(style.node_radius),
        "alpha": rounded(style.alpha),
    });
    if !option.joints.is_empty() {
        value["joints"] = json!(option.joints);
    }
    if let Some(skeleton) = &option.skeleton {
        value["skeleton"] = json!(skeleton);
    }
    value
}

/// A style number as JSON reports it: four decimals, not f32's tail.
fn rounded(value: f32) -> f64 {
    ((value as f64) * 10_000.0).round() / 10_000.0
}

fn parse_bool(value: &Value, field: &str) -> Result<bool, String> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(true),
            "false" | "0" | "no" | "off" => Ok(false),
            _ => Err(format!("{field} must be true or false")),
        },
        Value::Number(number) => Ok(number.as_f64().is_some_and(|value| value != 0.0)),
        _ => Err(format!("{field} must be true or false")),
    }
}

/// `#rrggbb`, or `[r, g, b]` in 0–255 (or all at most 1, read as fractions).
fn parse_color(value: &Value) -> Result<[f32; 4], String> {
    let fail = || "skeleton.color must be #rrggbb or [r, g, b]".to_owned();
    match value {
        Value::String(text) => {
            let hex = text.trim().trim_start_matches('#');
            if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(fail());
            }
            let channel = |range: std::ops::Range<usize>| {
                u8::from_str_radix(&hex[range], 16).unwrap_or(0) as f32 / 255.0
            };
            Ok([channel(0..2), channel(2..4), channel(4..6), 1.0])
        }
        Value::Array(items) if items.len() == 3 => {
            let mut channels = [0.0_f64; 3];
            for (index, item) in items.iter().enumerate() {
                let channel = item
                    .as_f64()
                    .filter(|value| value.is_finite())
                    .ok_or_else(fail)?;
                channels[index] = channel;
            }
            let scale = if channels.iter().all(|value| (0.0..=1.0).contains(value)) {
                1.0
            } else {
                1.0 / 255.0
            };
            Ok([
                (channels[0] * scale).clamp(0.0, 1.0) as f32,
                (channels[1] * scale).clamp(0.0, 1.0) as f32,
                (channels[2] * scale).clamp(0.0, 1.0) as f32,
                1.0,
            ])
        }
        _ => Err(fail()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn args(value: Value) -> Args {
        Args::parse(Some(value)).expect("args parse")
    }

    #[test]
    fn absent_and_false_are_no_overlay() {
        assert_eq!(parse_skeleton(&args(json!({}))).unwrap(), None);
        assert_eq!(
            parse_skeleton(&args(json!({"skeleton": false}))).unwrap(),
            None
        );
        assert_eq!(
            parse_skeleton(&args(json!({"skeleton": "off"}))).unwrap(),
            None
        );
        let style = parse_skeleton(&args(json!({"skeleton": true})))
            .unwrap()
            .expect("overlay");
        assert_eq!(style, BoneStyle::default());
        assert!(style.lines && style.dots);
    }

    #[test]
    fn the_bone_style_round_trips_through_describe() {
        let style = parse_skeleton(&args(json!({
            "skeleton": {
                "lines": false,
                "dots": true,
                "color": "#ff8000",
                "width": 4,
                "radius": 2.5,
                "alpha": 0.5,
                "joints": ["Hand"]
            }
        })))
        .unwrap()
        .expect("overlay");
        assert!(!style.lines);
        assert!(style.dots);
        assert_eq!(style.joints, vec!["Hand".to_owned()]);
        let described = describe_skeleton(&style);
        assert_eq!(described["color"], json!("#ff8000"));
        assert_eq!(described["alpha"], json!(0.5));
        assert_eq!(described["joints"], json!(["Hand"]));
    }

    #[test]
    fn colors_take_hex_and_either_scale() {
        assert_eq!(parse_color(&json!([255, 190, 48])).unwrap(), [1.0, 190.0 / 255.0, 48.0 / 255.0, 1.0]);
        assert_eq!(parse_color(&json!([1.0, 0.5, 0.0])).unwrap(), [1.0, 0.5, 0.0, 1.0]);
        assert_eq!(parse_color(&json!("#00ff7f")).unwrap(), [0.0, 1.0, 127.0 / 255.0, 1.0]);
        assert!(parse_color(&json!("amber")).is_err());
        assert!(parse_color(&json!([1, 2])).is_err());
    }

    #[test]
    fn unknown_bone_options_and_bad_numbers_are_refused() {
        assert!(parse_skeleton(&args(json!({"skeleton": {"bone": true}}))).is_err());
        assert!(parse_skeleton(&args(json!({"skeleton": {"width": 0}}))).is_err());
        assert!(parse_skeleton(&args(json!({"skeleton": {"radius": -1}}))).is_err());
        assert!(parse_skeleton(&args(json!({"skeleton": {"alpha": 2}}))).is_err());
    }

    #[test]
    fn curves_take_true_a_name_a_list_or_an_object() {
        assert_eq!(parse_curves(&args(json!({}))).unwrap(), None);
        assert_eq!(
            parse_curves(&args(json!({"curves": false}))).unwrap(),
            None
        );
        let all = parse_curves(&args(json!({"curves": true})))
            .unwrap()
            .expect("curves");
        assert!(all.joints.is_empty());
        assert_eq!(all.style, CurveStyle::default());
        let one = parse_curves(&args(json!({"curves": "Hand"})))
            .unwrap()
            .expect("curves");
        assert_eq!(one.joints, vec!["Hand".to_owned()]);
        let list = parse_curves(&args(json!({"curves": ["Hand", "Foot"]})))
            .unwrap()
            .expect("curves");
        assert_eq!(list.joints, vec!["Hand".to_owned(), "Foot".to_owned()]);
        let object = parse_curves(&args(json!({
            "curves": {
                "joints": ["Hand"],
                "skeleton": "/Armature/Armature",
                "rotation": false,
                "markers": false,
                "translation": true,
                "twist": false,
                "width": 3,
                "alpha": 0.5
            }
        })))
        .unwrap()
        .expect("curves");
        assert_eq!(object.skeleton.as_deref(), Some("/Armature/Armature"));
        assert!(object.style.translation);
        assert!(!object.style.rotation);
        assert!(!object.style.twist);
        assert!(!object.style.markers);
        assert_eq!(object.style.width, 3.0);
        assert_eq!(object.style.alpha, 0.5);
        let described = describe_curves(&object);
        assert_eq!(described["joints"], json!(["Hand"]));
        assert_eq!(described["skeleton"], json!("/Armature/Armature"));
        assert_eq!(described["markers"], json!(false));
    }

    #[test]
    fn unknown_curve_options_and_bad_numbers_are_refused() {
        assert!(parse_curves(&args(json!({"curves": {"path": true}}))).is_err());
        assert!(parse_curves(&args(json!({"curves": {"width": 0}}))).is_err());
        assert!(parse_curves(&args(json!({"curves": {"alpha": 2}}))).is_err());
        assert!(parse_curves(&args(json!({"curves": {"twist": "maybe"}}))).is_err());
    }

    #[test]
    fn the_skeleton_option_takes_joint_names_like_curves() {
        let one = parse_skeleton(&args(json!({"skeleton": "Hand"})))
            .unwrap()
            .expect("bones");
        assert_eq!(one.joints, vec!["Hand".to_owned()]);
        assert!(one.lines && one.dots);
        let list = parse_skeleton(&args(json!({"skeleton": ["Hand", "Foot"]})))
            .unwrap()
            .expect("bones");
        assert_eq!(list.joints, vec!["Hand".to_owned(), "Foot".to_owned()]);
        let by_alias = parse_skeleton(&args(json!({
            "skeleton": {"skeleton": "/Armature/Armature", "joints": ["Hand"]}
        })))
        .unwrap()
        .expect("bones");
        assert_eq!(by_alias.skeletons, vec!["/Armature/Armature".to_owned()]);
        assert_eq!(by_alias.joints, vec!["Hand".to_owned()]);
    }

    #[test]
    fn curves_take_node_options() {
        let curves = parse_curves(&args(json!({
            "curves": {"nodes": false, "time_nodes": true, "node_radius": 4}
        })))
        .unwrap()
        .expect("curves");
        assert!(!curves.style.nodes);
        assert!(curves.style.time_nodes);
        assert_eq!(curves.style.node_radius, 4.0);
        let described = describe_curves(&curves);
        assert_eq!(described["nodes"], json!(false));
        assert_eq!(described["time_nodes"], json!(true));
        assert_eq!(described["node_radius"], json!(4.0));
        assert!(parse_curves(&args(json!({"curves": {"node_radius": 0}}))).is_err());
    }

    #[test]
    fn curves_take_a_skeleton_by_either_name_and_only_one() {
        let one = parse_curves(&args(json!({"curves": {"skeletons": ["/A"]}})))
            .unwrap()
            .expect("curves");
        assert_eq!(one.skeleton.as_deref(), Some("/A"));
        let error =
            parse_curves(&args(json!({"curves": {"skeletons": ["/A", "/B"]}}))).unwrap_err();
        assert!(error.contains("one skeleton"), "{error}");
    }
}

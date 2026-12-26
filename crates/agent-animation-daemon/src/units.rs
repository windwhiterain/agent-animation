//! `units`: report an asset's units, and convert a copy to another unit.

use agent_animation::MainAxes;
use agent_usd::Stage;
use agent_usd::units as usd_units;
use serde_json::Value;

use crate::args::Args;

pub fn units(args: &Args) -> Result<Value, String> {
    let asset = args.required_string("asset", "units")?;
    let stage = Stage::open(&asset).map_err(|error| error.to_string())?;
    let info = usd_units::read(&stage).map_err(|error| error.to_string())?;
    let out = args.string("out");
    let target = match (
        args.string("to"),
        args.get("meters_per_unit").or(args.get("metersPerUnit")),
    ) {
        (Some(text), None) => Some(parse_target(&text)?),
        (None, Some(value)) => Some(parse_positive_value(value, "meters_per_unit")?),
        (Some(_), Some(_)) => return Err("give to or meters_per_unit, not both".into()),
        (None, None) => None,
    };

    if out.is_none() {
        if target.is_some() {
            return Err("units wants out when converting (or omit to to inspect)".into());
        }
        return Ok(serde_json::json!({
            "source": asset,
            "metersPerUnit": info.meters_per_unit,
            "authored": info.authored,
            "unit": usd_units::name(info.meters_per_unit),
            "upAxis": info.up_axis,
        }));
    }

    let out = out.expect("checked above");
    let target = target.ok_or("units out wants to <unit> or meters_per_unit <number>")?;
    let conversion = usd_units::convert(&asset, &out, target).map_err(|error| error.to_string())?;
    // The asset's sidecar (axis rules, face aliases) is configuration beside
    // the file, not USD: copy it beside the converted copy.
    if let Some(sidecar) = MainAxes::beside(&asset) {
        let destination = MainAxes::sidecar(&out);
        if sidecar != destination {
            std::fs::copy(&sidecar, &destination).map_err(|error| error.to_string())?;
        }
    }
    Ok(serde_json::json!({
        "source": asset,
        "out": out,
        "metersPerUnit": {
            "from": conversion.from_meters_per_unit,
            "to": conversion.to_meters_per_unit,
            "scale": conversion.scale,
            "authored": info.authored,
        },
        "unit": {
            "from": usd_units::name(conversion.from_meters_per_unit),
            "to": usd_units::name(conversion.to_meters_per_unit),
        },
        "upAxis": conversion.units.up_axis,
        "attributesScaled": conversion.attributes_scaled,
        "valuesScaled": conversion.values_scaled,
        "skipped": conversion.skipped,
    }))
}

fn parse_target(text: &str) -> Result<f64, String> {
    let normalized = text.trim().to_ascii_lowercase();
    let named = match normalized.as_str() {
        "m" | "meter" | "meters" | "metre" | "metres" => Some(1.0),
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => Some(0.01),
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => Some(0.001),
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => Some(1000.0),
        "in" | "inch" | "inches" => Some(0.0254),
        "ft" | "foot" | "feet" => Some(0.3048),
        "yd" | "yard" | "yards" => Some(0.9144),
        _ => None,
    };
    match named {
        Some(value) => Ok(value),
        None => parse_positive(&normalized, "to"),
    }
}

fn parse_positive(text: &str, name: &str) -> Result<f64, String> {
    let value: f64 = text
        .trim()
        .parse()
        .map_err(|_| format!("{name} wants a unit name or a positive number, not {text:?}"))?;
    if !(value.is_finite() && value > 0.0) {
        return Err(format!("{name} must be a positive number, not {text:?}"));
    }
    Ok(value)
}

fn parse_positive_value(value: &Value, name: &str) -> Result<f64, String> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .ok_or_else(|| format!("{name} must be a positive number")),
        Value::String(text) => parse_positive(text, name),
        _ => Err(format!("{name} must be a positive number")),
    }
    .and_then(|value| {
        if value.is_finite() && value > 0.0 {
            Ok(value)
        } else {
            Err(format!("{name} must be a positive number"))
        }
    })
}

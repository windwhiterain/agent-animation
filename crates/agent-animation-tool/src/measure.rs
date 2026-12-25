//! `measure`: numbers over a stretch of a clip.

use agent_animation_graph::{Animation, Measure, Measurement, Times};

use crate::arguments::Arguments;
use crate::asset::Asset;

pub fn measure(arguments: &Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let path = arguments.first().ok_or("measure wants an asset")?;
    let asset = Asset::open(path, arguments.value("--skeleton"))?;
    let rig = asset.rig();
    let animation = asset.animation();
    let measures = measures(arguments)?;
    let times = times(arguments, &animation)?;
    let measurements = measures
        .iter()
        .map(|measure| agent_animation_graph::measure(&rig, &animation, measure, &times))
        .collect::<Result<Vec<_>, _>>()?;
    if arguments.flag("--json") {
        say!("{}", serde_json::to_string_pretty(&measurements)?);
        return Ok(());
    }
    print_table(&measurements);
    Ok(())
}

/// The measures the command line asked for.
fn measures(arguments: &Arguments) -> Result<Vec<Measure>, Box<dyn std::error::Error>> {
    let mut measures = Vec::new();
    for value in arguments.values("--distance") {
        let (joint, point) = split(value, ':', "--distance")?;
        measures.push(Measure::Distance {
            joint: joint.to_owned(),
            to: [number(point, 0)?, number(point, 1)?, number(point, 2)?],
        });
    }
    for value in arguments.values("--height") {
        let (joint, ground) = split(value, ':', "--height")?;
        measures.push(Measure::Height {
            joint: joint.to_owned(),
            ground: ground.parse()?,
        });
    }
    for value in arguments.values("--between") {
        let (a, b) = split(value, ':', "--between")?;
        measures.push(Measure::Between {
            a: a.to_owned(),
            b: b.to_owned(),
        });
    }
    for value in arguments.values("--angle") {
        let mut parts = value.splitn(3, ':');
        let a = parts.next().unwrap_or_default();
        let b = parts.next().ok_or("--angle wants <a>:<b>:<c>")?;
        let c = parts.next().ok_or("--angle wants <a>:<b>:<c>")?;
        measures.push(Measure::Angle {
            a: a.to_owned(),
            b: b.to_owned(),
            c: c.to_owned(),
        });
    }
    for value in arguments.values("--channel") {
        measures.push(Measure::Weight {
            channel: value.to_owned(),
        });
    }
    if measures.is_empty() {
        return Err(
            "measure wants at least one of --distance, --height, --between, --angle, --channel"
                .into(),
        );
    }
    Ok(measures)
}

/// The times to measure at: the stretch that plays, one time code apart, unless
/// the command line says otherwise.
fn times(
    arguments: &Arguments,
    animation: &Animation,
) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    let number = |name: &str| -> Result<Option<f64>, Box<dyn std::error::Error>> {
        arguments.value(name).map(str::parse).transpose().map_err(Into::into)
    };
    let (start, end) = animation
        .range()
        .ok_or("the clip has no keys to measure")?;
    Ok(Times {
        start: Some(number("--from")?.unwrap_or(start)),
        end: Some(number("--to")?.unwrap_or(end)),
        step: Some(number("--step")?.unwrap_or(1.0)),
    }
    .resolve(animation)?)
}

fn split<'a>(
    value: &'a str,
    separator: char,
    option: &str,
) -> Result<(&'a str, &'a str), Box<dyn std::error::Error>> {
    value
        .split_once(separator)
        .ok_or_else(|| format!("{option} wants two parts separated by {separator}").into())
}

fn number(point: &str, index: usize) -> Result<f32, Box<dyn std::error::Error>> {
    point
        .split(',')
        .nth(index)
        .ok_or("a point is <x>,<y>,<z>")?
        .parse()
        .map_err(Into::into)
}

fn label(measure: &Measure) -> String {
    match measure {
        Measure::Distance { joint, to } => {
            format!("{joint} to ({:.2}, {:.2}, {:.2})", to[0], to[1], to[2])
        }
        Measure::Height { joint, ground } => format!("{joint} above {ground:.2}"),
        Measure::Between { a, b } => format!("{a} to {b}"),
        Measure::Angle { a, b, c } => format!("{a}-{b}-{c}"),
        // A channel's name is the asset's own path for it; the columns widen
        // to hold it rather than cutting the name into something ambiguous.
        Measure::Weight { channel } => format!("{channel} weight"),
    }
}

fn print_table(measurements: &[Measurement]) {
    let mut header = format!("{:>8}", "time");
    for measurement in measurements {
        header.push_str(&format!("  {:>28}", label(&measurement.measure)));
    }
    say!("{header}");
    let rows = measurements
        .iter()
        .map(|measurement| measurement.samples.len())
        .max()
        .unwrap_or(0);
    for row in 0..rows {
        let mut line = String::new();
        for (index, measurement) in measurements.iter().enumerate() {
            let Some((time, value)) = measurement.samples.get(row) else {
                continue;
            };
            if index == 0 {
                line.push_str(&format!("{time:>8.2}"));
            }
            line.push_str(&format!("  {value:>28.3}"));
        }
        say!("{line}");
    }
    for (name, bound) in [("min", 0), ("max", 1)] {
        let mut line = format!("{name:>8}");
        for measurement in measurements {
            let value = if bound == 0 {
                measurement.min
            } else {
                measurement.max
            };
            line.push_str(&format!(
                "  {:>28}",
                value.map_or_else(|| "-".to_owned(), |value| format!("{value:.3}"))
            ));
        }
        say!("{line}");
    }
}

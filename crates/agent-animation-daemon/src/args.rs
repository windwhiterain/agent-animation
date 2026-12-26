//! JSON arguments of one daemon command.
//!
//! A command names its arguments by name; a missing optional argument is
//! `None`, a missing required one is refused with the command's own words.
//! Numbers may arrive as JSON numbers or numeric strings, and a flat list may
//! be given as one value or a list.

use serde_json::Value;

pub struct Args {
    values: serde_json::Map<String, Value>,
}

impl Args {
    pub fn parse(value: Option<Value>) -> Result<Self, String> {
        let values = match value {
            None | Some(Value::Null) => serde_json::Map::new(),
            Some(Value::Object(map)) => map,
            Some(other) => {
                return Err(format!(
                    "a command's args must be a JSON object, not {other}"
                ));
            }
        };
        Ok(Self { values })
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.get(name).filter(|value| !value.is_null())
    }

    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn string(&self, name: &str) -> Option<String> {
        match self.get(name)? {
            Value::String(text) => Some(text.clone()),
            other => Some(other.to_string()),
        }
    }

    pub fn required_string(&self, name: &str, command: &str) -> Result<String, String> {
        self.string(name)
            .ok_or_else(|| format!("{command} wants {name}"))
    }

    pub fn flag(&self, name: &str) -> bool {
        match self.get(name) {
            Some(Value::Bool(value)) => *value,
            Some(Value::String(text)) => text == "true" || text == "1",
            Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
            _ => false,
        }
    }

    pub fn f64(&self, name: &str) -> Result<Option<f64>, String> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Number(number)) => number
                .as_f64()
                .map(Some)
                .ok_or_else(|| format!("{name} must be a number")),
            Some(Value::String(text)) => text
                .parse::<f64>()
                .map(Some)
                .map_err(|error| format!("{name}: {error}")),
            Some(_) => Err(format!("{name} must be a number")),
        }
    }

    pub fn required_f64(&self, name: &str, command: &str) -> Result<f64, String> {
        self.f64(name)?
            .ok_or_else(|| format!("{command} wants {name}"))
    }

    pub fn f32(&self, name: &str) -> Result<Option<f32>, String> {
        Ok(self.f64(name)?.map(|value| value as f32))
    }

    pub fn usize(&self, name: &str) -> Result<Option<usize>, String> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Number(number)) => number
                .as_u64()
                .map(|value| Some(value as usize))
                .ok_or_else(|| format!("{name} must be a non-negative integer")),
            Some(Value::String(text)) => text
                .parse::<usize>()
                .map(Some)
                .map_err(|error| format!("{name}: {error}")),
            Some(_) => Err(format!("{name} must be a non-negative integer")),
        }
    }

    /// A string list argument: one value or a list of values.
    pub fn strings(&self, name: &str) -> Result<Vec<String>, String> {
        match self.get(name) {
            None => Ok(Vec::new()),
            Some(Value::String(text)) => Ok(vec![text.clone()]),
            Some(Value::Array(items)) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Value::String(text) => values.push(text.clone()),
                        other => values.push(other.to_string()),
                    }
                }
                Ok(values)
            }
            Some(_) => Err(format!("{name} must be a string or a list of strings")),
        }
    }

    pub fn point(&self, name: &str) -> Result<Option<[f32; 3]>, String> {
        let value = match self.get(name) {
            None => return Ok(None),
            Some(value) => value,
        };
        match value {
            Value::String(text) => parse_point(text).map(Some),
            Value::Array(items) if items.len() == 3 => {
                let mut point = [0.0_f32; 3];
                for (index, item) in items.iter().enumerate() {
                    point[index] = item
                        .as_f64()
                        .ok_or_else(|| format!("{name} must be three numbers"))?
                        as f32;
                }
                Ok(Some(point))
            }
            _ => Err(format!("{name} must be [x, y, z] or \"x,y,z\"")),
        }
    }

    /// Whether a command may answer nodes from the daemon's node cache: on
    /// unless the call said `"cache": false`.
    pub fn cache_enabled(&self) -> bool {
        match self.get("cache") {
            None => true,
            Some(_) => self.flag("cache"),
        }
    }

    /// The window over sampled times: `from`, `to`, `step`; `at` is shorthand
    /// for ending the run at that time.
    pub fn window(&self) -> Result<agent_animation_graph::Window, String> {
        let to = match (self.f64("at")?, self.f64("to")?) {
            (Some(at), _) => Some(at),
            (None, to) => to,
        };
        Ok(agent_animation_graph::Window {
            from: self.f64("from")?,
            to,
            step: self.f64("step")?,
        })
    }
}

pub fn parse_point(text: &str) -> Result<[f32; 3], String> {
    let parts = text
        .split(',')
        .map(|part| part.trim().parse::<f32>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("a point is <x>,<y>,<z>: {error}"))?;
    if parts.len() != 3 {
        return Err("a point is <x>,<y>,<z>".into());
    }
    Ok([parts[0], parts[1], parts[2]])
}

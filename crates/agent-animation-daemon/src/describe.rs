//! `describe`: what a graph has to be written against.

use serde_json::Value;

use crate::args::Args;
use crate::asset::Asset;

pub fn describe(args: &Args) -> Result<Value, String> {
    let path = args.required_string("asset", "describe")?;
    let asset = Asset::open(&path, args.string("skeleton").as_deref())?;
    let description =
        agent_animation_graph::describe(&asset.stage, &asset.scene, &asset.axes, &asset.face);
    serde_json::to_value(description).map_err(|error| error.to_string())
}

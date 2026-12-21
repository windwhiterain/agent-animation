//! Command line for agents: describe a rig, measure a clip, run an animation
//! graph, read a trajectory.
//!
//! ```text
//! agent-animation-tool describe <asset> [--skeleton <path>] [--json]
//! agent-animation-tool measure  <asset> [--skeleton <path>] [--from T] [--to T] [--step S] [--json]
//!     (--distance <joint>:<x>,<y>,<z> | --height <joint>:<ground>
//!      | --between <a>:<b> | --angle <a>:<b>:<c>)...
//! agent-animation-tool run      <asset> --graph <file|-> [--out <asset>] [--skeleton <path>] [--json]
//! agent-animation-tool paths    <asset> [--skeleton <path>] [--from T] [--to T] [--step S]
//!     [--graph <file|-> [--layer N]] [--view side|front|top|xy|xz|yz] [--out <png>] [--json]
//!     (--joint <joint> | --controller <handle>)...
//! agent-animation-tool jumps    <asset> [--skeleton <path>] [--from T] [--to T] [--step S]
//!     [--threshold N] [--json]
//! ```
//!
//! `describe` prints what a graph has to be written against: joints and their
//! parents, where they sit and how long their bones are, the axis rules' stick
//! for each, the clip's keys and the stretch that plays, and the stage's rate.
//! `measure` prints numbers over a stretch of a clip. `run` composes a graph
//! written as JSON and, with `--out`, bakes it into a copy of the asset.
//! `paths` prints where a joint or a handle is at every sampled time, and with
//! `--out` draws the trajectories into a picture. `jumps` prints every joint
//! whose speed changes abruptly between two steps — the corners in the
//! trajectories `paths` draws — sharpest first.

mod arguments;
mod asset;
mod describe;
mod jumps;
mod measure;
mod paths;
mod png;
mod run;

use arguments::Arguments;

const USAGE: &str = "usage:
  agent-animation-tool describe <asset> [--skeleton <path>] [--json]
  agent-animation-tool measure  <asset> [--skeleton <path>] [--from T] [--to T] [--step S] [--json]
      (--distance <joint>:<x>,<y>,<z> | --height <joint>:<ground>
       | --between <a>:<b> | --angle <a>:<b>:<c>)...
  agent-animation-tool jumps    <asset> [--skeleton <path>] [--from T] [--to T] [--step S]
      [--threshold N] [--json]
  agent-animation-tool run      <asset> --graph <file|-> [--out <asset>] [--skeleton <path>] [--json]
  agent-animation-tool paths    <asset> [--skeleton <path>] [--from T] [--to T] [--step S]
      [--graph <file|-> [--layer N]] [--view side|front|top|xy|xz|yz] [--out <png>] [--json]
      (--joint <joint> | --controller <handle>)...";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let Some(command) = arguments.next() else {
        println!("{USAGE}");
        return Ok(());
    };
    let arguments = Arguments::parse(arguments)?;
    match command.as_str() {
        "describe" => describe::describe(&arguments),
        "measure" => measure::measure(&arguments),
        "jumps" => jumps::jumps(&arguments),
        "paths" => paths::paths(&arguments),
        "run" => run::run(&arguments),
        "--help" | "-h" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command {other}\n{USAGE}").into()),
    }
}

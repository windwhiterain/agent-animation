//! Command line for agents: describe a rig, measure a clip, run an animation
//! graph, read a trajectory.
//!
//! ```text
//! agent-animation-tool describe <asset> [--skeleton <path>] [--json]
//! agent-animation-tool measure  <asset> [--skeleton <path>] [--from T] [--to T] [--step S] [--json]
//!     (--distance <joint>:<x>,<y>,<z> | --height <joint>:<ground>
//!      | --between <a>:<b> | --angle <a>:<b>:<c>)...
//! agent-animation-tool run      --graph <file|-> [--from T] [--to T] [--step S] [--out <asset>] [--skeleton <path>] [--json]
//! agent-animation-tool paths    --graph <file|-> [--layer N] [--from T] [--to T] [--step S]
//!     [--view side|front|top|xy|xz|yz] [--out <png>] [--json]
//!     (--joint <joint> | --controller <handle>)...
//! agent-animation-tool jumps    <asset> [--skeleton <path>] [--from T] [--to T] [--step S]
//!     [--threshold N] [--json]
//! agent-animation-tool layers   --graph <file|-> [--layer N] [--at T] [--from T] [--to T] [--step S] [--skeleton <path>] [--json]
//! ```
//!
//! `describe` prints what a graph has to be written against: joints and their
//! parents, where they sit and how long their bones are, the axis rules' stick
//! for each, the clip's keys and the stretch that plays, and the stage's rate.
//! `measure` prints numbers over a stretch of a clip. `run` composes a graph
//! written as JSON — whose scenes come from its own `import` nodes — and, with
//! `--out`, bakes it into a copy of the imported scene. `paths` prints where a
//! joint or a handle is at every sampled time, and with `--out` draws the
//! trajectories into a picture. `jumps` prints every joint whose speed changes
//! abruptly between two steps — the corners in the trajectories `paths` draws
//! — sharpest first. `layers` prints what each layer of a graph wrote, moved,
//! turned and added, and what each solve asked for and did not get: worst
//! first over the clip, or every residual of one sampled time with `--at`.

/// Print a line to standard output, and say nothing when its reader has gone:
/// a `head` that closed the pipe is the caller's choice, not an error.
macro_rules! say {
    () => {{
        use std::io::Write;
        let _ = writeln!(std::io::stdout());
    }};
    ($($argument:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), $($argument)*);
    }};
}

mod arguments;
mod asset;
mod camera;
mod corner;
mod describe;
mod jumps;
mod layers;
mod measure;
mod paths;
mod png;
mod report;
mod run;

use arguments::Arguments;

const USAGE: &str = "usage:
  agent-animation-tool camera   add <asset> --out <copy> [--eye x,y,z --target x,y,z]
      [--yaw R] [--pitch R] [--distance D] [--start T] [--end T] | info <asset>
  agent-animation-tool describe <asset> [--skeleton <path>] [--json]
  agent-animation-tool measure  <asset> [--skeleton <path>] [--from T] [--to T] [--step S] [--json]
      (--distance <joint>:<x>,<y>,<z> | --height <joint>:<ground>
       | --between <a>:<b> | --angle <a>:<b>:<c>)...
  agent-animation-tool jumps    <asset> [--skeleton <path>] [--from T] [--to T] [--step S]
      [--threshold N] [--json]
  agent-animation-tool layers   --graph <file|-> [--layer N] [--at T] [--from T] [--to T] [--step S]
      [--skeleton <path>] [--json]
  agent-animation-tool run      --graph <file|-> [--from T] [--to T] [--step S] [--out <asset>]
      [--skeleton <path>] [--json]
  agent-animation-tool paths    --graph <file|-> [--layer N] [--from T] [--to T] [--step S]
      [--view side|front|top|xy|xz|yz] [--out <png>] [--json]
      (--joint <joint> | --controller <handle>)...";

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let Some(command) = arguments.next() else {
        say!("{USAGE}");
        return Ok(());
    };
    let arguments = Arguments::parse(arguments)?;
    match command.as_str() {
        "describe" => describe::describe(&arguments),
        "camera" => camera::camera(&arguments),
        "measure" => measure::measure(&arguments),
        "jumps" => jumps::jumps(&arguments),
        "layers" => layers::layers(&arguments),
        "paths" => paths::paths(&arguments),
        "run" => run::run(&arguments),
        "--help" | "-h" | "help" => {
            say!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command {other}\n{USAGE}").into()),
    }
}

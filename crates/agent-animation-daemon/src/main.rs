//! The animation daemon binary. Started on demand by the Python client — or by
//! a harness that wants a long-lived service — and reached over its rendezvous
//! file; all animation authoring goes through its JSON command protocol.

use std::path::PathBuf;

use agent_animation_daemon::server;

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut rendezvous: Option<PathBuf> = None;
    let mut bind = "127.0.0.1:0".to_owned();
    let mut workspace: Option<PathBuf> = None;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--rendezvous" => {
                rendezvous = Some(PathBuf::from(
                    arguments.next().ok_or("--rendezvous wants a path")?,
                ));
            }
            "--bind" => {
                bind = arguments.next().ok_or("--bind wants host:port")?;
            }
            "--workspace" => {
                workspace = Some(PathBuf::from(
                    arguments.next().ok_or("--workspace wants a path")?,
                ));
            }
            "-h" | "--help" => {
                println!(
                    "usage: agent-animation-daemon [--rendezvous PATH] [--bind HOST:PORT]\n\n\
                     A long-lived animation engine process. Clients connect through the\n\
                     rendezvous JSON file (default: $AGENT_ANIMATION_RENDEZVOUS or\n\
                     <tempdir>/agent-animation-daemon.json)."
                );
                return Ok(());
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let rendezvous = rendezvous.unwrap_or_else(server::default_rendezvous);
    server::serve(&rendezvous, &bind, workspace.as_deref())
}

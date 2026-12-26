//! The animation daemon: a long-lived process that owns the animation engine
//! and answers JSON commands over a local TCP connection.
//!
//! Clients are Python programs (see `python/agent_animation.py`) and the
//! thin command shim (`python/agent_animation_cli.py`); the CLI tool binaries
//! are not part of the architecture.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use agent_animation_graph::{Cache, DEFAULT_CAPACITY};

use crate::args::Args;
use crate::commands;
use crate::render::RenderService;

pub const PROTOCOL: u32 = 1;

pub struct Server {
    render: RenderService,
    /// The node cache: what each node of a graph answered, kept by the
    /// configuration, inputs and sampled times it answered from. Every
    /// command that composes a graph reads it and adds to it.
    cache: Cache,
}

impl Server {
    pub fn new() -> Self {
        Self {
            render: RenderService::new(),
            cache: Cache::new(cache_capacity()),
        }
    }

    pub fn dispatch(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let args = Args::parse(Some(args))?;
        match name {
            "hello" => Ok(json!({
                "protocol": PROTOCOL,
                "commands": commands::CATALOG.iter().map(|(name, description)| json!({
                    "name": name,
                    "description": description,
                })).collect::<Vec<_>>(),
                "server": "agent-animation-daemon",
            })),
            "describe" => commands::describe(&args),
            "frame" => commands::frame(&args, &mut self.cache),
            "measure" => commands::measure(&args),
            "jumps" => commands::jumps(&args),
            "layers" => commands::layers(&args, &mut self.cache),
            "paths" => commands::paths(&args, &mut self.cache),
            "run_graph" | "run" => commands::run_graph(&args, &mut self.cache),
            "units" | "convert-units" => commands::units(&args),
            "camera_add" | "camera" => commands::camera_add(&args),
            "camera_info" => commands::camera_info(&args),
            "render_still" => self.render.render_still(&args, &mut self.cache),
            "render_clip" => self.render.render_clip(&args, &mut self.cache),
            "shutdown" => Ok(json!({"stopping": true})),
            other => Err(format!("the daemon publishes no command {other:?}")),
        }
    }
}

/// How many node answers the daemon's cache holds: `DEFAULT_CAPACITY`,
/// unless `AGENT_ANIMATION_GRAPH_CACHE` names a count (`0` turns it off).
fn cache_capacity() -> usize {
    match std::env::var("AGENT_ANIMATION_GRAPH_CACHE") {
        Ok(text) => text.trim().parse().unwrap_or(DEFAULT_CAPACITY),
        Err(_) => DEFAULT_CAPACITY,
    }
}

pub struct Rendezvous {
    pub endpoint: String,
    pub pid: u32,
    pub protocol: u32,
}

impl Rendezvous {
    pub fn read(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        Some(Self {
            endpoint: value.get("endpoint")?.as_str()?.to_owned(),
            pid: value.get("pid")?.as_u64()? as u32,
            protocol: value.get("protocol")?.as_u64()? as u32,
        })
    }

    pub fn write(path: &Path, endpoint: &str, pid: u32) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let temp = path.with_extension(format!("tmp-{pid}"));
        let text = serde_json::to_string(&json!({
            "endpoint": endpoint,
            "pid": pid,
            "protocol": PROTOCOL,
        }))
        .map_err(|error| error.to_string())?;
        std::fs::write(&temp, text).map_err(|error| error.to_string())?;
        std::fs::rename(&temp, path).map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn remove_if_ours(path: &Path, pid: u32) {
        if let Some(existing) = Self::read(path) {
            if existing.pid == pid {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

pub fn serve(rendezvous: &Path, bind: &str, workspace: Option<&Path>) -> Result<(), String> {
    if let Some(workspace) = workspace {
        std::env::set_current_dir(workspace)
            .map_err(|error| format!("workspace {}: {error}", workspace.display()))?;
    }
    let listener = TcpListener::bind(bind).map_err(|error| error.to_string())?;
    let endpoint = listener.local_addr().map_err(|error| error.to_string())?.to_string();
    let pid = std::process::id();
    Rendezvous::write(rendezvous, &endpoint, pid)?;
    eprintln!("agent-animation-daemon listening on {endpoint} (rendezvous {})", rendezvous.display());

    let mut server = Server::new();
    let mut stopping = false;
    while !stopping {
        let (stream, _) = listener.accept().map_err(|error| error.to_string())?;
        stopping = handle(stream, &mut server)?;
    }
    Rendezvous::remove_if_ours(rendezvous, pid);
    Ok(())
}

fn handle(stream: TcpStream, server: &mut Server) -> Result<bool, String> {
    stream
        .set_nodelay(true)
        .map_err(|error| error.to_string())?;
    let mut writer = stream.try_clone().map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        let count = reader.read_line(&mut line).map_err(|error| error.to_string())?;
        if count == 0 {
            return Ok(false);
        }
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(error) => {
                write_reply(&mut writer, false, format!("invalid request JSON: {error}"), Value::Null)?;
                continue;
            }
        };
        let name = request
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let args = request
            .get("args")
            .cloned()
            .unwrap_or(Value::Object(Default::default()));
        let shutdown = name == "shutdown";
        let (ok, message, data) = match server.dispatch(&name, args) {
            Ok(data) => (true, String::new(), data),
            Err(message) => (false, message, Value::Null),
        };
        write_reply(&mut writer, ok, message, data)?;
        if shutdown && ok {
            return Ok(true);
        }
    }
}

fn write_reply(
    writer: &mut TcpStream,
    ok: bool,
    message: String,
    data: Value,
) -> Result<(), String> {
    let payload = json!({ "ok": ok, "message": message, "data": data });
    let mut text = serde_json::to_string(&payload).map_err(|error| error.to_string())?;
    text.push('\n');
    writer
        .write_all(text.as_bytes())
        .map_err(|error| error.to_string())?;
    writer.flush().map_err(|error| error.to_string())
}

pub fn default_rendezvous() -> PathBuf {
    if let Ok(path) = std::env::var("AGENT_ANIMATION_RENDEZVOUS") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    std::env::temp_dir().join("agent-animation-daemon.json")
}

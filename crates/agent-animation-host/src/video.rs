//! Writing a rendered frame sequence to a video file.
//!
//! The renderer answers one frame at a time, as PNG bytes; `ffmpeg` reads a
//! stream of PNGs on its standard input and encodes them. No encoder is linked:
//! `ffmpeg` is a process the machine has to provide, which is why this sits in
//! the host, beside the tools that drive the renderer, and not in the renderer.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, Command, Stdio};

/// An `ffmpeg` process that is fed one PNG per frame and writes one video file.
///
/// Dropped without [`VideoWriter::finish`], the process is killed: a half-fed
/// encoder must not outlive the writer that fed it.
pub struct VideoWriter {
    child: Child,
    stdin: Option<ChildStdin>,
    stderr: Option<ChildStderr>,
    frames: u64,
    finished: bool,
}

impl VideoWriter {
    /// Start `ffmpeg` for a `width` × `height` H.264 file played at
    /// `frames_per_second`.
    ///
    /// The frame rate is the rate the frames are played back at, not the rate
    /// they are rendered at. Both extents must be even and non-zero: the
    /// output's 4:2:0 chroma subsampling has half the resolution of its luma.
    pub fn spawn(
        output: &Path,
        width: u32,
        height: u32,
        frames_per_second: f64,
    ) -> io::Result<Self> {
        if width == 0 || height == 0 || width % 2 != 0 || height % 2 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("a {width}×{height} frame is not encodable; both extents must be even"),
            ));
        }
        if !frames_per_second.is_finite() || frames_per_second <= 0.0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{frames_per_second} is not a frame rate"),
            ));
        }
        let mut child = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args([
                "-f",
                "image2pipe",
                "-framerate",
                &frames_per_second.to_string(),
                "-c:v",
                "png",
                "-i",
                "pipe:0",
            ])
            .args([
                "-an",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-crf",
                "18",
                "-movflags",
                "+faststart",
            ])
            .arg(output)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => io::Error::new(
                    io::ErrorKind::NotFound,
                    "ffmpeg was not found on PATH; install it to write video",
                ),
                _ => error,
            })?;
        let stdin = child.stdin.take();
        let stderr = child.stderr.take();
        Ok(Self {
            child,
            stdin,
            stderr,
            frames: 0,
            finished: false,
        })
    }

    /// Feed one frame, as the PNG bytes the renderer returned.
    pub fn write_frame(&mut self, png: &[u8]) -> io::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::other("the video stream is already closed"))?;
        stdin.write_all(png)?;
        self.frames += 1;
        Ok(())
    }

    /// How many frames have been fed.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Close the stream and wait for `ffmpeg` to write the file. A failing
    /// encoder is an error carrying what it said.
    pub fn finish(mut self) -> io::Result<()> {
        self.finished = true;
        // Closing the pipe is what tells the encoder the stream has ended.
        self.stdin = None;
        let mut said = String::new();
        if let Some(mut stderr) = self.stderr.take() {
            stderr.read_to_string(&mut said)?;
        }
        let status = self.child.wait()?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "ffmpeg exited with {status}: {}",
                said.trim()
            )));
        }
        Ok(())
    }
}

impl Drop for VideoWriter {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

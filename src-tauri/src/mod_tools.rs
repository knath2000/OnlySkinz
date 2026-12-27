//! Runs the bundled `mod-tools` program.

use crate::workspace::Workspace;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Why a step of a patcher run did not finish.
#[derive(Debug)]
pub enum Failure {
    /// The run was stopped or replaced by a newer one. Nothing to report.
    Cancelled,
    Message(String),
}

impl<E: std::fmt::Display> From<E> for Failure {
    fn from(error: E) -> Self {
        Failure::Message(error.to_string())
    }
}

#[derive(Clone)]
pub struct ModTools {
    binary: PathBuf,
}

impl ModTools {
    pub fn locate() -> Result<Self, String> {
        // Production: Tauri bundles the sidecar as "mod-tools" next to the app binary.
        let bundled = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("mod-tools")))
            .filter(|path| path.exists());
        if let Some(binary) = bundled {
            return Self::at(binary);
        }

        // Dev: the binary lives in src-tauri/binaries/ with the target triple suffix.
        let triple = if cfg!(target_arch = "aarch64") {
            "aarch64-apple-darwin"
        } else {
            "x86_64-apple-darwin"
        };
        Self::at(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("binaries")
                .join(format!("mod-tools-{}", triple)),
        )
    }

    pub fn at(binary: PathBuf) -> Result<Self, String> {
        if !binary.exists() {
            return Err(format!("mod-tools not found at {:?}", binary));
        }
        Ok(Self { binary })
    }

    /// Run a command to completion, killing it if `cancelled` turns true. Only
    /// for commands that do not touch the running game.
    pub fn run(
        &self,
        workspace: &Workspace,
        args: &[String],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), Failure> {
        if cancelled() {
            return Err(Failure::Cancelled);
        }
        workspace.log(format!("command start: {} {:?}", self.binary.display(), args));
        let mut child = self
            .command(args)
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to run mod-tools: {}", e))?;
        // Drain both pipes while waiting, or a chatty command would block on a full one.
        let stdout = read_all(child.stdout.take());
        let stderr = read_all(child.stderr.take());

        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if cancelled() {
                child.kill().ok();
                child.wait().ok();
                workspace.log("command cancelled");
                return Err(Failure::Cancelled);
            }
            thread::sleep(POLL_INTERVAL);
        };

        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();
        let (stdout, stderr) = (stdout.trim(), stderr.trim());
        workspace.log(format!(
            "command exit: success={} code={:?}\nstdout:\n{}\nstderr:\n{}",
            status.success(),
            status.code(),
            stdout,
            stderr
        ));
        if status.success() {
            return Ok(());
        }
        Err(Failure::Message(format!(
            "mod-tools failed (exit {}): {}",
            status.code().unwrap_or(-1),
            format!("{}\n{}", stdout, stderr).trim()
        )))
    }

    /// Start a long-running command. The caller owns the process.
    pub fn spawn(&self, args: &[String]) -> std::io::Result<Child> {
        self.command(args).stdin(Stdio::piped()).spawn()
    }

    fn command(&self, args: &[String]) -> Command {
        let mut command = Command::new(&self.binary);
        command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }
}

fn read_all(pipe: Option<impl Read + Send + 'static>) -> JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            pipe.read_to_end(&mut bytes).ok();
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

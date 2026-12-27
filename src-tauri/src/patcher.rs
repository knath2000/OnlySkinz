//! The patcher session: at most one run at a time, from import to game exit.
//!
//! Two live injectors on the same game make the kernel kill the newer one, so a
//! run holds `Shared::running` until its process has exited, and the next run
//! waits for that. Starting or stopping only changes which run is current; the
//! run itself notices, shuts its own process down, and stops reporting status.

use crate::mod_tools::{Failure, ModTools};
use crate::overlay;
use crate::state::PatcherStatus;
use crate::workspace::Workspace;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, ExitStatus};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

const STALE_OVERLAY_MSG: &str = "Game was updated since these skins were applied; re-apply your skins.";

/// Shown when the injector's byte-pattern scan no longer matches the game
/// binary. Unlike a stale overlay, this cannot be fixed by re-applying: the app
/// itself needs updating for the new build.
const INJECTOR_INCOMPATIBLE_MSG: &str =
    "This League patch changed the game binary. OnlySkinz needs an update to work with it. Download the latest version.";

const INJECTOR_TEST_MODES: [&str; 4] = ["scan-only", "wad-verify-only", "fopen-only", "full"];

const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// How long a run that is being replaced gets to exit before SIGTERM, and then
/// before SIGKILL.
const GRACEFUL_EXIT: Duration = Duration::from_secs(3);
const TERM_EXIT: Duration = Duration::from_millis(1500);

#[derive(Clone, Default)]
pub struct Patcher(Arc<Shared>);

#[derive(Default)]
struct Shared {
    session: Mutex<Session>,
    /// Held by a run for as long as it may have a process or use the workspace.
    running: Mutex<()>,
}

#[derive(Default)]
struct Session {
    status: PatcherStatus,
    /// Changes on every start and stop. A run whose id is not this one is over.
    current: u64,
    last_started: u64,
}

impl Patcher {
    /// Build an overlay from `archives` and serve it to the game. Replaces any
    /// run in progress. Returns at once; progress is reported by `status`.
    pub fn apply(&self, tools: ModTools, workspace: Workspace, game_path: String, archives: Vec<String>) {
        self.start(PatcherStatus::Importing, workspace, move |run, workspace| {
            workspace.log(format!("apply: run={} game={} archives={:?}", run.id, game_path, archives));
            overlay::build(
                &tools,
                workspace,
                &game_path,
                &archives,
                &|status| run.set_status(status),
                &|| !run.is_current(),
            )?;
            run.set_status(PatcherStatus::WaitingForGame);
            run.inject(&tools, workspace, &workspace.overlay(), &workspace.config(), &game_path, "none")
        });
    }

    /// Run the injector in one of its diagnostic modes with an empty overlay.
    pub fn test_injector(
        &self,
        tools: ModTools,
        workspace: Workspace,
        game_path: String,
        mode: String,
    ) -> Result<(), String> {
        if !INJECTOR_TEST_MODES.contains(&mode.as_str()) {
            return Err("Invalid injector test mode".to_string());
        }
        self.start(PatcherStatus::WaitingForGame, workspace, move |run, workspace| {
            workspace.log(format!("injector test: run={} mode={} game={}", run.id, mode, game_path));
            let overlay = workspace.dir().join("injector-test-overlay");
            let config = workspace.dir().join("injector-test-config");
            let _ = fs::remove_dir_all(&overlay);
            fs::create_dir_all(&overlay)?;
            fs::write(&config, "")?;
            run.inject(&tools, workspace, &overlay, &config, &game_path, &mode)
        });
        Ok(())
    }

    /// End the current run, whatever stage it is in. The injector finishes any
    /// patch it has in flight before it exits, so its process can outlive this call.
    pub fn stop(&self) {
        let mut session = self.0.session();
        session.current += 1;
        session.status = PatcherStatus::Idle;
    }

    pub fn status(&self) -> PatcherStatus {
        self.0.session().status.clone()
    }

    /// Do something that no run may overlap with, such as deleting its files.
    pub fn while_idle(&self, action: impl FnOnce()) -> Result<(), String> {
        let _running = match self.0.running.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return Err("Cannot clear while patcher is running".to_string())
            }
        };
        action();
        Ok(())
    }

    fn start(
        &self,
        first_status: PatcherStatus,
        workspace: Workspace,
        work: impl FnOnce(&Run, &Workspace) -> Result<(), Failure> + Send + 'static,
    ) {
        let run = {
            let mut session = self.0.session();
            session.current += 1;
            session.last_started = session.current;
            session.status = first_status;
            Run { id: session.current, shared: self.0.clone() }
        };
        thread::spawn(move || {
            let _running = run.shared.running.lock().unwrap_or_else(|e| e.into_inner());
            if !run.is_current() {
                return;
            }
            let status = match work(&run, &workspace) {
                Ok(()) | Err(Failure::Cancelled) => PatcherStatus::Idle,
                Err(Failure::Message(e)) => {
                    workspace.log(format!("run {} failed: {}", run.id, e));
                    PatcherStatus::Error(e)
                }
            };
            run.set_status(status);
        });
    }
}

impl Shared {
    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct Run {
    id: u64,
    shared: Arc<Shared>,
}

impl Run {
    fn is_current(&self) -> bool {
        self.shared.session().current == self.id
    }

    /// True once a newer run is waiting for this one, as opposed to a plain stop.
    fn is_replaced(&self) -> bool {
        self.shared.session().last_started > self.id
    }

    /// Ignored once this run is over, so it cannot overwrite a newer one's status.
    fn set_status(&self, status: PatcherStatus) {
        let mut session = self.shared.session();
        if session.current == self.id {
            session.status = status;
        }
    }

    /// Serve `overlay` to the game until the injector exits or the run is over.
    fn inject(
        &self,
        tools: &ModTools,
        workspace: &Workspace,
        overlay: &Path,
        config: &Path,
        game_path: &str,
        opts: &str,
    ) -> Result<(), Failure> {
        if !self.is_current() {
            return Err(Failure::Cancelled);
        }
        let mut child = tools
            .spawn(&[
                "runoverlay".to_string(),
                overlay.to_string_lossy().into_owned(),
                config.to_string_lossy().into_owned(),
                format!("--game:{}", game_path),
                format!("--opts:{}", opts),
            ])
            .map_err(|e| format!("Failed to start patcher: {}", e))?;
        workspace.log(format!("runoverlay spawned: pid={} overlay={}", child.id(), overlay.display()));

        // A reason the injector gave for not being able to continue. It keeps
        // printing status lines and can exit cleanly afterwards, so the first
        // reason is kept and wins over both.
        let problem = OnceLock::new();
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let exit = thread::scope(|scope| {
            scope.spawn(|| {
                for_each_line(stdout, |line| {
                    workspace.log(format!("stdout: {}", line));
                    match line.strip_prefix("Status: ") {
                        Some("Overlay is stale") => {
                            problem.set(STALE_OVERLAY_MSG).ok();
                        }
                        Some(message) if problem.get().is_none() => {
                            if let Some(status) = injector_status(message) {
                                self.set_status(status);
                            }
                        }
                        _ => {}
                    }
                })
            });
            scope.spawn(|| {
                for_each_line(stderr, |line| {
                    workspace.log(format!("stderr: {}", line));
                    // The injector finds wad_verify by scanning the game binary
                    // for a byte pattern. If a League patch moved it, retrying
                    // is pointless.
                    if line.contains("Failed to find wad_verify") {
                        problem.set(INJECTOR_INCOMPATIBLE_MSG).ok();
                    }
                })
            });
            self.wait_for_exit(&mut child, || problem.get().is_some())
        })
        .map_err(|e| format!("Failed to wait for patcher: {}", e))?;
        workspace.log(format!("runoverlay exit: {}", exit));

        if !self.is_current() {
            return Err(Failure::Cancelled);
        }
        if let Some(problem) = problem.get() {
            return Err(Failure::Message(problem.to_string()));
        }
        if !exit.success() {
            return Err(Failure::Message(format!(
                "Patcher exited unexpectedly ({})",
                describe_exit(exit)
            )));
        }
        Ok(())
    }

    /// Wait for the injector, asking it to exit once the run is over or `gave_up`.
    ///
    /// It is forced only when a newer run needs it gone: it may be holding the
    /// game suspended mid-patch, and must otherwise be left to finish.
    fn wait_for_exit(&self, child: &mut Child, gave_up: impl Fn() -> bool) -> std::io::Result<ExitStatus> {
        let mut stdin = child.stdin.take();
        let mut asked_at = None;
        let mut terminated_at = None;
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            match (asked_at, terminated_at) {
                (None, _) if !self.is_current() || gave_up() => {
                    if let Some(mut pipe) = stdin.take() {
                        pipe.write_all(b"\n").ok();
                    }
                    asked_at = Some(Instant::now());
                }
                (Some(asked), None) if asked.elapsed() > GRACEFUL_EXIT && self.is_replaced() => {
                    // Not reaped yet, so the pid still belongs to this child.
                    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
                    terminated_at = Some(Instant::now());
                }
                (_, Some(terminated)) if terminated.elapsed() > TERM_EXIT => {
                    child.kill().ok();
                }
                _ => {}
            }
            thread::sleep(POLL_INTERVAL);
        }
    }
}

/// The status for one of the injector's `Status:` messages, if the UI shows it.
fn injector_status(message: &str) -> Option<PatcherStatus> {
    match message {
        "Waiting for league match to start" => Some(PatcherStatus::WaitingForGame),
        "Found League" => Some(PatcherStatus::FoundGame),
        "Scanning" | "Wait initialized" | "Saving" | "Wait patchable" => Some(PatcherStatus::Scanning),
        "Patching" => Some(PatcherStatus::Patching),
        "Waiting for exit" => Some(PatcherStatus::InGame),
        "League exited" => Some(PatcherStatus::GameExited),
        _ => None,
    }
}

fn describe_exit(exit: ExitStatus) -> String {
    match (exit.code(), exit.signal()) {
        (Some(code), _) => format!("exit code {}", code),
        (None, Some(signal)) => {
            let name = match signal {
                libc::SIGHUP => "SIGHUP",
                libc::SIGINT => "SIGINT",
                libc::SIGQUIT => "SIGQUIT",
                libc::SIGABRT => "SIGABRT",
                libc::SIGKILL => "SIGKILL",
                libc::SIGBUS => "SIGBUS",
                libc::SIGSEGV => "SIGSEGV",
                libc::SIGPIPE => "SIGPIPE",
                libc::SIGTERM => "SIGTERM",
                _ => "?",
            };
            format!("killed by signal {} ({})", signal, name)
        }
        (None, None) => "unknown".to_string(),
    }
}

fn for_each_line(pipe: Option<impl Read>, mut handle: impl FnMut(&str)) {
    let Some(pipe) = pipe else { return };
    for line in BufReader::new(pipe).lines().map_while(Result::ok) {
        eprintln!("[onlyskinz] mod-tools: {}", line);
        handle(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    /// A patcher driving a shell script in place of mod-tools. The script logs
    /// every command it is given to `calls`.
    struct Fixture {
        dir: PathBuf,
        patcher: Patcher,
    }

    /// Exits when told to, like the real injector.
    const RUN_UNTIL_STOPPED: &str = r#"echo "Status: Waiting for league match to start"; read _; echo exited >> "$DIR/calls""#;

    impl Fixture {
        fn new(name: &str, import: &str, runoverlay: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("onlyskinz-patcher-{}", name));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let script = format!(
                "#!/bin/sh\nDIR='{}'\necho \"$1\" >> \"$DIR/calls\"\ncase \"$1\" in\nimport) {} ;;\nrunoverlay) {} ;;\nesac\n",
                dir.display(),
                import,
                runoverlay
            );
            let binary = dir.join("mod-tools");
            fs::write(&binary, script).unwrap();
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
            Self { dir, patcher: Patcher::default() }
        }

        fn tools(&self) -> ModTools {
            ModTools::at(self.dir.join("mod-tools")).unwrap()
        }

        fn workspace(&self) -> Workspace {
            Workspace::at(self.dir.join("work"))
        }

        fn apply(&self) {
            self.patcher.apply(self.tools(), self.workspace(), "/game".into(), vec!["a.zip".into()]);
        }

        fn test_injector(&self, mode: &str) -> Result<(), String> {
            self.patcher.test_injector(self.tools(), self.workspace(), "/game".into(), mode.into())
        }

        fn calls(&self) -> Vec<String> {
            fs::read_to_string(self.dir.join("calls"))
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect()
        }

        fn wait_until(&self, what: &str, condition: impl Fn() -> bool) {
            let deadline = Instant::now() + Duration::from_secs(15);
            while !condition() {
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for {}; status {:?}, calls {:?}",
                    what,
                    self.patcher.status(),
                    self.calls()
                );
                thread::sleep(Duration::from_millis(10));
            }
        }

        fn wait_for_call(&self, call: &str) {
            self.wait_until(call, || self.calls().iter().any(|c| c == call));
        }

        fn wait_until_idle(&self) {
            self.wait_until("the run to end", || self.patcher.while_idle(|| {}).is_ok());
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.patcher.stop();
        }
    }

    #[test]
    fn apply_builds_an_overlay_then_serves_it_until_stopped() {
        let f = Fixture::new("happy", ":", RUN_UNTIL_STOPPED);
        f.apply();
        f.wait_for_call("runoverlay");
        assert_eq!(f.calls(), ["import", "mkoverlay", "runoverlay"]);
        f.wait_until("waiting for game", || f.patcher.status() == PatcherStatus::WaitingForGame);

        f.patcher.stop();
        assert_eq!(f.patcher.status(), PatcherStatus::Idle);
        f.wait_until_idle();
        assert_eq!(f.calls().last().unwrap(), "exited");
        assert_eq!(f.patcher.status(), PatcherStatus::Idle);
    }

    #[test]
    fn stop_during_import_never_starts_the_injector() {
        let f = Fixture::new("stop-import", "exec sleep 30", RUN_UNTIL_STOPPED);
        f.apply();
        f.wait_for_call("import");
        f.patcher.stop();
        f.wait_until_idle();
        assert_eq!(f.calls(), ["import"]);
        assert_eq!(f.patcher.status(), PatcherStatus::Idle);
    }

    #[test]
    fn files_cannot_be_cleared_until_a_stopped_injector_has_exited() {
        let f = Fixture::new("clear", ":", "read _; sleep 0.5; echo exited >> \"$DIR/calls\"");
        f.apply();
        f.wait_for_call("runoverlay");
        assert!(f.patcher.while_idle(|| {}).is_err());
        f.patcher.stop();
        assert!(f.patcher.while_idle(|| {}).is_err());
        f.wait_until_idle();
        assert_eq!(f.calls().last().unwrap(), "exited");
    }

    #[test]
    fn a_new_run_waits_for_the_previous_injector_to_exit() {
        let f = Fixture::new("replace", ":", RUN_UNTIL_STOPPED);
        f.apply();
        f.wait_for_call("runoverlay");
        f.test_injector("scan-only").unwrap();
        f.wait_until("second injector", || f.calls().len() == 5);
        assert_eq!(f.calls(), ["import", "mkoverlay", "runoverlay", "exited", "runoverlay"]);
        assert_eq!(f.patcher.status(), PatcherStatus::WaitingForGame);
    }

    #[test]
    fn an_injector_that_ignores_requests_to_exit_is_killed_for_a_new_run() {
        let f = Fixture::new("hung", ":", "trap '' TERM; while :; do sleep 0.1; done");
        f.apply();
        f.wait_for_call("runoverlay");
        f.apply();
        f.wait_until("second injector", || {
            f.calls().iter().filter(|c| *c == "runoverlay").count() == 2
        });
        // End the second one too: nothing replaces it, so it would be left alone.
        f.patcher.stop();
        f.patcher.start(PatcherStatus::Idle, f.workspace(), |_, _| Ok(()));
        f.wait_until_idle();
    }

    #[test]
    fn invalid_test_mode_leaves_the_current_run_alone() {
        let f = Fixture::new("bad-mode", ":", RUN_UNTIL_STOPPED);
        f.apply();
        f.wait_for_call("runoverlay");
        assert!(f.test_injector("nonsense").is_err());
        thread::sleep(POLL_INTERVAL * 3);
        assert_eq!(f.patcher.status(), PatcherStatus::WaitingForGame);
        assert_eq!(f.calls().last().unwrap(), "runoverlay");
    }

    #[test]
    fn an_injector_that_cannot_start_is_reported() {
        let f = Fixture::new("spawn-fails", ":", ":");
        let binary = f.dir.join("mod-tools");
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o644)).unwrap();
        f.test_injector("scan-only").unwrap();
        f.wait_until("error", || {
            matches!(f.patcher.status(), PatcherStatus::Error(e) if e.starts_with("Failed to start patcher"))
        });
    }

    #[test]
    fn a_crash_is_reported_with_its_exit_code() {
        let f = Fixture::new("crash", ":", "exit 3");
        f.apply();
        let expected = PatcherStatus::Error("Patcher exited unexpectedly (exit code 3)".into());
        f.wait_until("crash", || f.patcher.status() == expected);
    }

    #[test]
    fn an_incompatible_game_binary_ends_the_run_with_the_update_message() {
        let f = Fixture::new(
            "incompatible",
            ":",
            "echo 'Failed to find wad_verify' >&2; read _; echo 'Status: Scanning'",
        );
        f.apply();
        let expected = PatcherStatus::Error(INJECTOR_INCOMPATIBLE_MSG.into());
        f.wait_until("update message", || f.patcher.status() == expected);
        f.wait_until_idle();
        assert_eq!(f.patcher.status(), expected);
    }

    #[test]
    fn a_stale_overlay_is_explained_even_though_the_injector_exits_cleanly() {
        let f = Fixture::new("stale", ":", "echo 'Status: Overlay is stale'");
        f.apply();
        let expected = PatcherStatus::Error(STALE_OVERLAY_MSG.into());
        f.wait_until("stale message", || f.patcher.status() == expected);
    }
}

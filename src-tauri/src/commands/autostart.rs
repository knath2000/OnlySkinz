//! "Launch at login", as a LaunchAgent of the console user.
//!
//! The Tauri autostart plugin writes to `$HOME/Library/LaunchAgents`. This app
//! runs as root, so that is `/var/root`, which no login session ever reads.

use crate::console_user::ConsoleUser;
use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{chown, fchown, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

struct LaunchAgent {
    label: String,
    owner: ConsoleUser,
}

impl LaunchAgent {
    fn for_app(app: &AppHandle) -> Result<Self, String> {
        Ok(Self {
            label: app.package_info().name.clone(),
            owner: ConsoleUser::current().ok_or("Could not find the logged-in user")?,
        })
    }

    fn dir(&self) -> PathBuf {
        self.owner.home.join("Library").join("LaunchAgents")
    }

    fn file(&self) -> PathBuf {
        self.dir().join(format!("{}.plist", self.label))
    }

    fn is_enabled(&self) -> bool {
        self.file().exists()
    }

    fn enable(&self, program: &Path) -> io::Result<()> {
        let dir = self.dir();
        if !dir.exists() {
            fs::create_dir(&dir)?;
            chown(&dir, Some(self.owner.uid), Some(self.owner.gid))?;
        }

        // Write a new file and move it into place. Root must not write through
        // whatever may already be at the final path, such as a link.
        let temp = dir.join(format!(".{}.plist.new", self.label));
        let _ = fs::remove_file(&temp);
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o644).open(&temp)?;
        let written = file
            .write_all(self.plist(program).as_bytes())
            // launchd ignores an agent that others could have written.
            .and_then(|_| file.set_permissions(Permissions::from_mode(0o644)))
            .and_then(|_| fchown(&file, Some(self.owner.uid), Some(self.owner.gid)))
            .and_then(|_| fs::rename(&temp, self.file()));
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written
    }

    fn disable(&self) -> io::Result<()> {
        match fs::remove_file(self.file()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn plist(&self, program: &Path) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
            escape_xml(&self.label),
            escape_xml(&program.to_string_lossy())
        )
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[tauri::command]
pub fn is_autostart_enabled(app: AppHandle) -> Result<bool, String> {
    Ok(LaunchAgent::for_app(&app)?.is_enabled())
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    let agent = LaunchAgent::for_app(&app)?;
    let result = if enabled {
        std::env::current_exe().and_then(|exe| agent.enable(&exe))
    } else {
        agent.disable()
    };
    result.map_err(|e| format!("Could not change launch at login: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, MetadataExt};
    use std::process::Command;

    fn agent(name: &str) -> LaunchAgent {
        let home = std::env::temp_dir().join(format!("onlyskinz-autostart-{}", name));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("Library")).unwrap();
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        LaunchAgent { label: "OnlySkinz".into(), owner: ConsoleUser { uid, gid, home } }
    }

    fn plist_value(file: &Path, key: &str) -> String {
        let output = Command::new("plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(file)
            .output()
            .unwrap();
        assert!(output.status.success(), "plutil rejected {}", file.display());
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    }

    #[test]
    fn enabling_writes_an_agent_the_users_login_session_can_load() {
        let agent = agent("enable");
        assert!(!agent.is_enabled());
        let program = Path::new("/Applications/Skins & <Co>.app/Contents/MacOS/onlyskinz");
        agent.enable(program).unwrap();
        assert!(agent.is_enabled());

        let file = agent.owner.home.join("Library/LaunchAgents/OnlySkinz.plist");
        assert_eq!(plist_value(&file, "Label"), "OnlySkinz");
        assert_eq!(plist_value(&file, "ProgramArguments.0"), program.to_str().unwrap());
        assert_eq!(plist_value(&file, "RunAtLoad"), "true");
        let meta = fs::metadata(&file).unwrap();
        assert_eq!(meta.uid(), agent.owner.uid);
        assert_eq!(meta.mode() & 0o777, 0o644);
    }

    #[test]
    fn disabling_removes_the_agent_and_is_safe_to_repeat() {
        let agent = agent("disable");
        agent.enable(Path::new("/x")).unwrap();
        agent.disable().unwrap();
        assert!(!agent.is_enabled());
        agent.disable().unwrap();
    }

    #[test]
    fn enabling_replaces_a_link_instead_of_writing_through_it() {
        let agent = agent("link");
        let target = agent.owner.home.join("target");
        fs::write(&target, "untouched").unwrap();
        fs::create_dir(agent.dir()).unwrap();
        symlink(&target, agent.file()).unwrap();
        agent.enable(Path::new("/x")).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");
        assert_eq!(plist_value(&agent.file(), "Label"), "OnlySkinz");
    }
}

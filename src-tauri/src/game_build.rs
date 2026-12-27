//! Which League build is installed, and whether the overlay still matches it.

use crate::workspace::Workspace;
use serde::Serialize;
use std::fs;
use std::path::Path;

/// Written by `mod-tools mkoverlay`, read back here to decide whether an overlay
/// still matches the installed game. Keep in sync with build_id.cpp.
const BUILD_STAMP_NAME: &str = ".onlyskinz-build";

/// Records the game build the current overlay was built against. Kept separate
/// from the overlay's own stamp so a patch is still detected after the stale
/// overlay has been swept.
const APPLIED_BUILD_FILE: &str = "last_applied_build";

/// Identifies the installed League build. Riot rewrites the release ID on every
/// patch, so a change here means any existing overlay WAD is stale.
///
/// Mirrors `patcher::game_build_id` in mod-tools/lib/patcher/build_id.cpp so the
/// UI can make the same judgement without launching the injector.
fn game_build_id(game_path: &str) -> Option<String> {
    // game_path is <install>/Contents/LoL/Game; Game.ok sits in <install>/Contents/LoL.
    let install = Path::new(game_path).parent()?;

    if let Some(line) = fs::read_to_string(install.join("Game.ok"))
        .ok()
        .and_then(|c| c.lines().next().map(|l| l.trim().to_string()))
        .filter(|l| !l.is_empty())
    {
        if let Some(rest) = line.split("/releases/").nth(1) {
            if let Some(id) = rest.split('.').next() {
                if !id.is_empty() {
                    return Some(format!("release:{}", id));
                }
            }
        }
        return Some(format!("gameok:{}", line));
    }

    // Fall back to the executable's bundle version when Game.ok is missing.
    let plist = fs::read_to_string(
        Path::new(game_path)
            .join("LeagueofLegends.app")
            .join("Contents")
            .join("Info.plist"),
    )
    .ok()?;
    let after_key = plist.split("<key>CFBundleVersion</key>").nth(1)?;
    let value = after_key.split("<string>").nth(1)?.split("</string>").next()?;
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(format!("version:{}", value))
    }
}

fn read_build_stamp(overlay_dir: &Path) -> Option<String> {
    fs::read_to_string(overlay_dir.join(BUILD_STAMP_NAME))
        .ok()
        .and_then(|c| c.lines().next().map(|l| l.trim().to_string()))
        .filter(|l| !l.is_empty())
}

/// True when the overlay was built for a game build other than the installed
/// one. False when either identity is unknown, so an unstamped overlay is never
/// treated as stale.
fn overlay_is_stale(overlay_dir: &Path, game_path: &str) -> bool {
    let Some(stamped) = read_build_stamp(overlay_dir) else {
        return false;
    };
    match game_build_id(game_path) {
        Some(current) => stamped != current,
        None => false,
    }
}

/// Delete a stale overlay instead of leaving it reachable.
///
/// The injector serves the overlay as a stand-in for the game's own WADs. If it
/// was built before the installed game build, serving it makes the client fail
/// the WAD mount, write SOFT_REPAIR, and trigger a repair loop. The injector
/// refuses stale overlays on its own, but removing the files means a stale
/// overlay cannot be reached even if that check is bypassed.
pub fn sweep_stale_overlay(workspace: &Workspace, game_path: &str) {
    let overlay = workspace.overlay();
    if !overlay_is_stale(&overlay, game_path) {
        return;
    }

    workspace.log(format!(
        "removing stale overlay: built for {:?}, game is {:?}",
        read_build_stamp(&overlay),
        game_build_id(game_path)
    ));
    let _ = fs::remove_dir_all(&overlay);
    let _ = fs::remove_dir_all(workspace.installed());
}

/// Remember the build an overlay was just made for, so a later game patch is
/// still detected after the stale overlay has been swept.
pub fn record_applied_build(workspace: &Workspace, game_path: &str) {
    if let Some(build) = game_build_id(game_path) {
        write_baseline(workspace.dir(), game_path, &build);
    }
}

pub fn update_status(workspace: &Workspace, game_path: &str) -> GameUpdateStatus {
    let current_build = game_build_id(game_path);
    let applied_build = read_baseline(workspace.dir(), game_path);
    let league_updated = match (&applied_build, &current_build) {
        (Some(applied), Some(current)) => applied != current,
        _ => false,
    };
    GameUpdateStatus {
        league_updated,
        overlay_stale: overlay_is_stale(&workspace.overlay(), game_path),
        current_build,
        applied_build,
    }
}

/// Whether the installed game has changed since skins were last applied.
#[derive(Debug, Clone, Default, Serialize)]
pub struct GameUpdateStatus {
    pub current_build: Option<String>,
    pub applied_build: Option<String>,
    /// Both identities are known and differ: the game was patched.
    pub league_updated: bool,
    /// An overlay exists on disk stamped for a different build.
    pub overlay_stale: bool,
}

/// Baseline build recorded at the last successful Apply, scoped to one install
/// so switching game paths does not read as a patch.
fn read_baseline(base: &Path, game_path: &str) -> Option<String> {
    let raw = fs::read_to_string(base.join(APPLIED_BUILD_FILE)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    if value.get("game_path").and_then(|v| v.as_str()) != Some(game_path) {
        return None;
    }
    value
        .get("build")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

fn write_baseline(base: &Path, game_path: &str, build: &str) {
    let value = serde_json::json!({ "game_path": game_path, "build": build });
    let _ = fs::write(base.join(APPLIED_BUILD_FILE), value.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Builds a throwaway `<install>/Contents/LoL/Game` tree with the given
    /// Game.ok contents (and optionally an Info.plist for the fallback path).
    fn fake_install(tag: &str, game_ok: Option<&str>, plist_version: Option<&str>) -> PathBuf {
        let root = std::env::temp_dir().join(format!("onlyskinz-buildid-{}", tag));
        let _ = fs::remove_dir_all(&root);
        let install = root.join("Contents").join("LoL");
        let game = install.join("Game");
        fs::create_dir_all(&game).unwrap();
        if let Some(contents) = game_ok {
            fs::write(install.join("Game.ok"), contents).unwrap();
        }
        if let Some(version) = plist_version {
            let contents = game.join("LeagueofLegends.app").join("Contents");
            fs::create_dir_all(&contents).unwrap();
            fs::write(
                contents.join("Info.plist"),
                format!(
                    "<plist><dict><key>CFBundleVersion</key><string>{}</string></dict></plist>",
                    version
                ),
            )
            .unwrap();
        }
        game
    }

    #[test]
    fn build_id_comes_from_game_ok_release_url() {
        let game = fake_install(
            "release",
            Some("https://lol.secure.dyn.riotcdn.net/channels/public/releases/B0DE7A4FF23DB6B4.manifest\nen_US\nmac\n"),
            None,
        );
        assert_eq!(
            game_build_id(game.to_str().unwrap()).as_deref(),
            Some("release:B0DE7A4FF23DB6B4")
        );
    }

    #[test]
    fn build_id_falls_back_to_bundle_version() {
        let game = fake_install("version", None, Some("16.21.8298620"));
        assert_eq!(
            game_build_id(game.to_str().unwrap()).as_deref(),
            Some("version:16.21.8298620")
        );
    }

    #[test]
    fn build_id_is_none_when_install_is_unidentifiable() {
        let game = fake_install("unknown", None, None);
        assert_eq!(game_build_id(game.to_str().unwrap()), None);
    }

    #[test]
    fn unstamped_overlay_is_not_stale() {
        let game = fake_install("unstamped", Some("https://x/releases/AAAA.manifest\n"), None);
        let overlay = std::env::temp_dir().join("onlyskinz-buildid-unstamped-overlay");
        let _ = fs::remove_dir_all(&overlay);
        fs::create_dir_all(&overlay).unwrap();
        assert!(!overlay_is_stale(&overlay, game.to_str().unwrap()));
    }

    #[test]
    fn stale_overlay_is_detected_only_on_mismatch() {
        let game = fake_install("stale", Some("https://x/releases/AAAA.manifest\n"), None);
        let overlay = std::env::temp_dir().join("onlyskinz-buildid-stale-overlay");
        let _ = fs::remove_dir_all(&overlay);
        fs::create_dir_all(&overlay).unwrap();

        fs::write(overlay.join(BUILD_STAMP_NAME), "release:AAAA\n").unwrap();
        assert!(!overlay_is_stale(&overlay, game.to_str().unwrap()));

        fs::write(overlay.join(BUILD_STAMP_NAME), "release:BBBB\n").unwrap();
        assert!(overlay_is_stale(&overlay, game.to_str().unwrap()));
    }

    #[test]
    fn unidentifiable_install_never_blocks_an_overlay() {
        let game = fake_install("noblock", None, None);
        let overlay = std::env::temp_dir().join("onlyskinz-buildid-noblock-overlay");
        let _ = fs::remove_dir_all(&overlay);
        fs::create_dir_all(&overlay).unwrap();
        fs::write(overlay.join(BUILD_STAMP_NAME), "release:AAAA\n").unwrap();
        assert!(!overlay_is_stale(&overlay, game.to_str().unwrap()));
    }

    #[test]
    fn baseline_round_trips_and_is_scoped_to_one_install() {
        let base = std::env::temp_dir().join("onlyskinz-baseline-test");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        assert_eq!(read_baseline(&base, "/game/A"), None);
        write_baseline(&base, "/game/A", "release:AAAA");
        assert_eq!(read_baseline(&base, "/game/A").as_deref(), Some("release:AAAA"));
        // A different install must not inherit the baseline.
        assert_eq!(read_baseline(&base, "/game/B"), None);
    }
}

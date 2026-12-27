//! Turns skin archives into an overlay the injector can serve.

use crate::game_build;
use crate::mod_tools::{Failure, ModTools};
use crate::state::PatcherStatus;
use crate::workspace::Workspace;
use std::fs;
use std::path::Path;

/// Replace the workspace's overlay with one built from `archives`.
///
/// The previous overlay is discarded first, so a failed or cancelled build never
/// leaves a stale one for the injector to find.
pub fn build(
    tools: &ModTools,
    workspace: &Workspace,
    game_path: &str,
    archives: &[String],
    set_status: &dyn Fn(PatcherStatus),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), Failure> {
    let installed = workspace.installed();
    let overlay = workspace.overlay();
    workspace.clear();
    fs::create_dir_all(&installed)?;
    fs::create_dir_all(&overlay)?;
    fs::write(workspace.config(), "")?;

    let game_arg = format!("--game:{}", game_path);
    let mut mod_names = Vec::new();
    for (i, archive) in archives.iter().enumerate() {
        let mod_name = format!("mod_{}", i);
        let args = [
            "import".to_string(),
            archive.clone(),
            installed.join(&mod_name).to_string_lossy().into_owned(),
            game_arg.clone(),
        ];
        tools.run(workspace, &args, cancelled)?;
        mod_names.push(mod_name);
    }

    set_status(PatcherStatus::BuildingOverlay);
    let mut args = vec![
        "mkoverlay".to_string(),
        installed.to_string_lossy().into_owned(),
        overlay.to_string_lossy().into_owned(),
        game_arg,
        format!("--mods:{}", mod_names.join("/")),
    ];
    let sound_copies: String = mod_names
        .iter()
        .map(|name| rose_sound_copies(&installed.join(name)))
        .collect();
    if !sound_copies.is_empty() {
        let list = workspace.dir().join("rose_sounds.tsv");
        fs::write(&list, &sound_copies)?;
        workspace.log(format!("rose_sounds: {} copies", sound_copies.lines().count()));
        args.push(format!("--rose:{}", list.to_string_lossy()));
    }
    tools.run(workspace, &args, cancelled).map_err(|failure| match failure {
        Failure::Message(e) if e.to_lowercase().contains("conflict") => Failure::Message(
            "You can't apply two skins to the same champion at once. Deselect one and try again."
                .to_string(),
        ),
        other => other,
    })?;

    game_build::record_applied_build(workspace, game_path);
    Ok(())
}

/// The audio bank copies a Rose-format mod asks for, one `wad\tfrom\tto` line each.
///
/// Such a mod can replace a sound event bank and rely on these copies for the
/// matching audio. Without them its events point at sounds the base bank does
/// not have, and go silent.
fn rose_sound_copies(mod_dir: &Path) -> String {
    let copies = fs::read_to_string(mod_dir.join("META").join("rose_sounds.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|value| value.get("copies")?.as_array().cloned())
        .unwrap_or_default();
    copies
        .iter()
        .filter_map(|copy| {
            let field = |name| copy.get(name)?.as_str().filter(|value| !value.is_empty());
            Some(format!("{}\t{}\t{}\n", field("wad")?, field("from")?, field("to")?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rose_sound_copies_skips_incomplete_entries_and_missing_files() {
        let dir = std::env::temp_dir().join("onlyskinz-rose-sounds");
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(rose_sound_copies(&dir), "");

        fs::create_dir_all(dir.join("META")).unwrap();
        fs::write(
            dir.join("META").join("rose_sounds.json"),
            r#"{"copies":[{"wad":"Briar","from":"a.bnk","to":"b.bnk"},{"wad":"Briar","from":"a.bnk"}]}"#,
        )
        .unwrap();
        assert_eq!(rose_sound_copies(&dir), "Briar\ta.bnk\tb.bnk\n");
    }
}

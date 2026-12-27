use super::dir_size;
use crate::game_build::{self, GameUpdateStatus};
use crate::mod_tools::ModTools;
use crate::patcher::Patcher;
use crate::state::{AppState, PatcherStatus};
use crate::workspace::Workspace;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, State};

fn game_path(state: &Mutex<AppState>) -> Result<Option<String>, String> {
    Ok(state.lock().map_err(|e| e.to_string())?.game_path.clone())
}

#[tauri::command]
pub fn apply_skins(
    app: AppHandle,
    state: State<'_, Arc<Mutex<AppState>>>,
    patcher: State<'_, Patcher>,
    zip_paths: Vec<String>,
) -> Result<(), String> {
    if zip_paths.is_empty() {
        return Err("No skins selected".to_string());
    }
    let game_path = game_path(&state)?.ok_or("Game path not set")?;
    patcher.apply(ModTools::locate()?, Workspace::open(&app), game_path, zip_paths);
    Ok(())
}

#[tauri::command]
pub fn test_injector(
    app: AppHandle,
    state: State<'_, Arc<Mutex<AppState>>>,
    patcher: State<'_, Patcher>,
    mode: String,
) -> Result<(), String> {
    let game_path = game_path(&state)?.ok_or("Game path not set")?;
    patcher.test_injector(ModTools::locate()?, Workspace::open(&app), game_path, mode)
}

#[tauri::command]
pub fn stop_patcher(patcher: State<'_, Patcher>) {
    patcher.stop();
}

#[tauri::command]
pub fn get_patcher_status(patcher: State<'_, Patcher>) -> PatcherStatus {
    patcher.status()
}

/// Reports whether the installed game build changed since skins were last
/// applied, and whether an on-disk overlay is stale. Cheap (reads Game.ok and a
/// small file), so the UI can poll it and re-check on focus.
#[tauri::command]
pub fn get_game_update_status(
    app: AppHandle,
    state: State<'_, Arc<Mutex<AppState>>>,
) -> Result<GameUpdateStatus, String> {
    Ok(match game_path(&state)? {
        Some(path) => game_build::update_status(&Workspace::open(&app), &path),
        None => GameUpdateStatus::default(),
    })
}

#[tauri::command]
pub fn get_work_dir_size(app: AppHandle) -> u64 {
    let workspace = Workspace::open(&app);
    dir_size(&workspace.installed()) + dir_size(&workspace.overlay())
}

#[tauri::command]
pub fn clear_work_dir(app: AppHandle, patcher: State<'_, Patcher>) -> Result<(), String> {
    patcher.while_idle(|| Workspace::open(&app).clear())
}

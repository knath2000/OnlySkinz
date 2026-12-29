use crate::champ_select::{self, ChampSelect, ChampSelectWatcher};
use tauri::State;

/// Returns the local player's currently selected champion, not a lock-in guarantee.
/// Missing client/session, other phases, or no selected champion return None.
#[tauri::command]
pub async fn get_champ_select_champion() -> Result<Option<i64>, String> {
    tauri::async_runtime::spawn_blocking(champ_select::selected_champion)
        .await
        .map_err(|_| "LCU lookup could not complete".to_owned())?
}

/// What the watcher last reported, for a page that loaded after it did.
#[tauri::command]
pub fn get_champ_select_state(watcher: State<'_, ChampSelectWatcher>) -> ChampSelect {
    watcher.current()
}

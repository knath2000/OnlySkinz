use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub enum AppStatus {
    #[default]
    Idle,
    GameDetected,
    GameNotFound,
    Error(String),
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub enum PatcherStatus {
    #[default]
    Idle,
    Importing,
    BuildingOverlay,
    WaitingForGame,
    FoundGame,
    Scanning,
    Patching,
    InGame,
    GameExited,
    Error(String),
}

#[derive(Debug, Default)]
pub struct AppState {
    pub game_path: Option<String>,
    pub status: AppStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadedSkin {
    pub champion_name: String,
    pub skin_name: String,
    pub zip_path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomEntry {
    pub name: String,
    pub file_path: String,
}

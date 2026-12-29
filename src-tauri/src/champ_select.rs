//! Champion select as the League client reports it.
//!
//! The watcher polls from here rather than from the page, because macOS slows
//! down the timers of a page whose window is covered by the League client.

use crate::lcu::{parse_json, Client};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// Sent to the page with a `ChampSelect` whenever it changes.
const EVENT: &str = "champ-select";

const POLL_CHAMP_SELECT: Duration = Duration::from_secs(1);
const POLL_CLIENT_OPEN: Duration = Duration::from_secs(2);
const POLL_NO_CLIENT: Duration = Duration::from_secs(5);

/// Failed polls in a row before champ select counts as over, so that one slow
/// answer doesn't end it.
const MAX_FAILURES: u32 = 3;

const PHASE_PATH: &str = "/lol-gameflow/v1/gameflow-phase";
const SESSION_PATH: &str = "/lol-champ-select/v1/session";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Not in champ select, including after someone dodged.
    #[default]
    None,
    ChampSelect,
    /// Champ select ended and the game is loading or running.
    GameStarting,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampSelect {
    pub phase: Phase,
    /// The local player's champion once it is locked in, never while hovering.
    pub locked_champion_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    local_player_cell_id: i64,
    #[serde(default)]
    my_team: Vec<Player>,
    /// Bans and picks, grouped by turn. Empty where champions are dealt out, as in ARAM.
    #[serde(default)]
    actions: Vec<Vec<Action>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Player {
    cell_id: i64,
    #[serde(default)]
    champion_id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Action {
    #[serde(default)]
    actor_cell_id: i64,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    completed: bool,
}

impl Session {
    fn selected_champion(&self) -> Option<i64> {
        self.my_team
            .iter()
            .find(|player| player.cell_id == self.local_player_cell_id)
            .map(|player| player.champion_id)
            .filter(|id| *id > 0)
    }

    fn locked_champion(&self) -> Option<i64> {
        let still_picking = self.actions.iter().flatten().any(|action| {
            action.actor_cell_id == self.local_player_cell_id
                && action.kind == "pick"
                && !action.completed
        });
        self.selected_champion().filter(|_| !still_picking)
    }
}

type Get<'a> = &'a mut dyn FnMut(&str) -> Result<Option<String>, String>;

fn read_phase(get: Get) -> Result<Phase, String> {
    let Some(phase) = get(PHASE_PATH)? else {
        return Ok(Phase::None);
    };
    Ok(match parse_json::<String>(&phase)?.as_str() {
        "ChampSelect" => Phase::ChampSelect,
        "GameStart" | "InProgress" | "Reconnect" => Phase::GameStarting,
        _ => Phase::None,
    })
}

fn read_session(get: Get) -> Result<Option<Session>, String> {
    get(SESSION_PATH)?.as_deref().map(parse_json).transpose()
}

fn read_selected(get: Get) -> Result<Option<i64>, String> {
    if read_phase(get)? != Phase::ChampSelect {
        return Ok(None);
    }
    Ok(read_session(get)?.and_then(|session| session.selected_champion()))
}

fn read_champ_select(get: Get) -> Result<ChampSelect, String> {
    let phase = read_phase(get)?;
    let locked_champion_id = match phase {
        Phase::ChampSelect => read_session(get)?.and_then(|session| session.locked_champion()),
        _ => None,
    };
    Ok(ChampSelect { phase, locked_champion_id })
}

/// The champion the local player has selected right now, locked in or not.
pub fn selected_champion() -> Result<Option<i64>, String> {
    match Client::connect()? {
        Some(client) => read_selected(&mut |path| client.get(path)),
        None => Ok(None),
    }
}

/// One look at the client.
enum Poll {
    Read(ChampSelect),
    NoClient,
    Failed,
}

#[derive(Default)]
struct Tracker {
    state: ChampSelect,
    failures: u32,
}

impl Tracker {
    /// Returns whether the state changed.
    fn observe(&mut self, poll: Poll) -> bool {
        self.failures = match poll {
            Poll::Failed => self.failures + 1,
            _ => 0,
        };
        let next = match poll {
            Poll::Read(state) => state,
            // The client can be set to close itself when a game starts.
            Poll::NoClient if self.state.phase != Phase::None => {
                ChampSelect { phase: Phase::GameStarting, locked_champion_id: None }
            }
            Poll::Failed if self.failures < MAX_FAILURES => return false,
            Poll::NoClient | Poll::Failed => ChampSelect::default(),
        };
        let changed = next != self.state;
        self.state = next;
        changed
    }
}

#[derive(Clone, Default)]
pub struct ChampSelectWatcher(Arc<Mutex<Tracker>>);

impl ChampSelectWatcher {
    pub fn current(&self) -> ChampSelect {
        self.tracker().state.clone()
    }

    /// Watch the client for as long as the app runs.
    pub fn start(&self, app: AppHandle) {
        let watcher = self.clone();
        thread::spawn(move || {
            let mut client = None;
            loop {
                let poll = poll(&mut client);
                let no_client = matches!(poll, Poll::NoClient);
                let changed = watcher.tracker().observe(poll);
                let state = watcher.current();
                if changed {
                    app.emit(EVENT, &state).ok();
                }
                thread::sleep(match state.phase {
                    Phase::ChampSelect => POLL_CHAMP_SELECT,
                    _ if no_client => POLL_NO_CLIENT,
                    _ => POLL_CLIENT_OPEN,
                });
            }
        });
    }

    fn tracker(&self) -> MutexGuard<'_, Tracker> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn poll(client: &mut Option<Client>) -> Poll {
    if client.is_none() {
        match Client::connect() {
            Ok(Some(connected)) => *client = Some(connected),
            Ok(None) => return Poll::NoClient,
            Err(_) => return Poll::Failed,
        }
    }
    let Some(connected) = client.as_ref() else {
        return Poll::NoClient;
    };
    match read_champ_select(&mut |path| connected.get(path)) {
        Ok(state) => Poll::Read(state),
        Err(_) => {
            *client = None;
            Poll::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = r#"{
        "localPlayerCellId": 3,
        "myTeam": [
            {"cellId": 1, "championId": 22},
            {"cellId": 3, "championId": 103, "championPickIntent": 99}
        ],
        "theirTeam": [{"cellId": 3, "championId": 55}]
    }"#;

    fn selected(body: &str) -> Result<Option<i64>, String> {
        Ok(parse_json::<Session>(body)?.selected_champion())
    }

    fn locked(champion: i64, actions: &str) -> Option<i64> {
        let body = format!(
            r#"{{"localPlayerCellId":3,"myTeam":[{{"cellId":3,"championId":{champion}}}],"actions":{actions}}}"#
        );
        parse_json::<Session>(&body).unwrap().locked_champion()
    }

    fn in_champ_select(champion: Option<i64>) -> ChampSelect {
        ChampSelect { phase: Phase::ChampSelect, locked_champion_id: champion }
    }

    #[test]
    fn selects_local_player_on_my_team_not_intent() {
        assert_eq!(selected(SESSION), Ok(Some(103)));
    }

    #[test]
    fn missing_local_player_returns_none() {
        let fixture = r#"{"localPlayerCellId":7,"myTeam":[{"cellId":1,"championId":22}]}"#;
        assert_eq!(selected(fixture), Ok(None));
        assert_eq!(selected(r#"{"localPlayerCellId":7}"#), Ok(None));
    }

    #[test]
    fn zero_or_missing_champion_does_not_use_pick_intent() {
        for player in [
            r#"{"cellId":3,"championId":0,"championPickIntent":99}"#,
            r#"{"cellId":3,"championPickIntent":99}"#,
        ] {
            let fixture = format!(r#"{{"localPlayerCellId":3,"myTeam":[{player}]}}"#);
            assert_eq!(selected(&fixture), Ok(None));
        }
    }

    #[test]
    fn malformed_json_and_schema_return_sanitized_errors() {
        for fixture in ["secret-invalid-json", "null", r#"{"localPlayerCellId":"secret"}"#] {
            assert_eq!(selected(fixture), Err("Invalid LCU response".to_owned()));
        }
    }

    #[test]
    fn hovering_is_not_locked_in() {
        let pick = |completed| {
            format!(r#"[[{{"actorCellId":3,"championId":82,"type":"pick","completed":{completed}}}]]"#)
        };
        assert_eq!(locked(82, &pick(false)), None);
        assert_eq!(locked(82, &pick(true)), Some(82));
        assert_eq!(locked(0, &pick(true)), None);
    }

    #[test]
    fn only_the_players_own_picks_count() {
        let actions = r#"[
            [{"actorCellId":3,"type":"ban","completed":false}],
            [{"actorCellId":3,"type":"pick","completed":true}, {"actorCellId":4,"type":"pick","completed":false}]
        ]"#;
        assert_eq!(locked(82, actions), Some(82));
    }

    #[test]
    fn dealt_champions_are_locked_without_a_pick() {
        assert_eq!(locked(82, "[]"), Some(82));
    }

    #[test]
    fn other_phases_stop_before_the_session_request() {
        for (response, phase) in [
            (None, Phase::None),
            (Some(r#""Lobby""#), Phase::None),
            (Some(r#""InProgress""#), Phase::GameStarting),
        ] {
            let mut paths = Vec::new();
            let mut get = |path: &str| {
                paths.push(path.to_owned());
                Ok(response.map(str::to_owned))
            };
            assert_eq!(
                read_champ_select(&mut get),
                Ok(ChampSelect { phase, locked_champion_id: None })
            );
            assert_eq!(read_selected(&mut get), Ok(None));
            assert_eq!(paths, [PHASE_PATH, PHASE_PATH]);
        }
    }

    #[test]
    fn champ_select_session_or_404_is_handled() {
        for (session, expected) in [(None, None), (Some(SESSION), Some(103))] {
            let mut get = |path: &str| {
                Ok(match path {
                    PHASE_PATH => Some(r#""ChampSelect""#.to_owned()),
                    _ => session.map(str::to_owned),
                })
            };
            assert_eq!(read_champ_select(&mut get), Ok(in_champ_select(expected)));
            assert_eq!(read_selected(&mut get), Ok(expected));
        }
    }

    #[test]
    fn phase_parse_and_request_errors_propagate() {
        assert_eq!(
            read_champ_select(&mut |_| Ok(Some("{}".to_owned()))),
            Err("Invalid LCU response".to_owned())
        );
        assert_eq!(
            read_selected(&mut |_| Err("LCU request failed".to_owned())),
            Err("LCU request failed".to_owned())
        );
    }

    #[test]
    fn reports_only_changes_including_a_champion_swap() {
        let mut tracker = Tracker::default();
        assert!(!tracker.observe(Poll::Read(ChampSelect::default())));
        assert!(tracker.observe(Poll::Read(in_champ_select(None))));
        assert!(tracker.observe(Poll::Read(in_champ_select(Some(82)))));
        assert!(!tracker.observe(Poll::Read(in_champ_select(Some(82)))));
        assert!(tracker.observe(Poll::Read(in_champ_select(Some(103)))));
    }

    #[test]
    fn a_dodge_is_not_a_game_start() {
        let mut tracker = Tracker::default();
        tracker.observe(Poll::Read(in_champ_select(Some(82))));
        assert!(tracker.observe(Poll::Read(ChampSelect::default())));
        assert_eq!(tracker.state.phase, Phase::None);
    }

    #[test]
    fn champ_select_survives_failed_polls_until_the_third_in_a_row() {
        let mut tracker = Tracker::default();
        let state = in_champ_select(Some(82));
        tracker.observe(Poll::Read(state.clone()));
        for _ in 0..2 {
            assert!(!tracker.observe(Poll::Failed));
            assert!(!tracker.observe(Poll::Failed));
            assert!(!tracker.observe(Poll::Read(state.clone())));
        }
        assert!(!tracker.observe(Poll::Failed));
        assert!(!tracker.observe(Poll::Failed));
        assert!(tracker.observe(Poll::Failed));
        assert_eq!(tracker.state, ChampSelect::default());
    }

    #[test]
    fn a_client_that_closes_in_champ_select_means_the_game_is_starting() {
        let mut tracker = Tracker::default();
        assert!(!tracker.observe(Poll::NoClient));
        tracker.observe(Poll::Read(in_champ_select(Some(82))));
        assert!(tracker.observe(Poll::NoClient));
        assert_eq!(tracker.state.phase, Phase::GameStarting);
        assert!(!tracker.observe(Poll::NoClient));
    }

    #[test]
    fn serializes_for_the_page() {
        assert_eq!(
            serde_json::to_string(&in_champ_select(Some(82))).unwrap(),
            r#"{"phase":"champSelect","lockedChampionId":82}"#
        );
    }
}

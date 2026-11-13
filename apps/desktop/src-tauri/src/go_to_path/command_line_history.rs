//! Persistent history of the command line under the panes.
//!
//! Same list machinery as the ⌘G recents (`crate::recents`), its own file. An entry is
//! the text the person ran; refused input never reaches this store (the frontend's only
//! `add` call site gates it).

use serde::{Deserialize, Serialize};

use crate::recents::{RecentEntry, RecentsFile};
use cmdr_recents::RecentItem;

/// Fixed cap on remembered lines.
pub const MAX_COMMAND_LINE_HISTORY: usize = 50;

/// The command-line history. Loaded at startup; read and written through
/// `crate::commands::go_to_path`.
pub static COMMAND_LINE_HISTORY: RecentsFile<CommandLineHistoryEntry> = RecentsFile::new();

/// A single command-line history entry, persisted verbatim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CommandLineHistoryEntry {
    pub id: String,
    /// Unix epoch milliseconds.
    pub timestamp: i64,
    /// The line in its canonical form (`cd <path>` or the command's display name), never raw input.
    pub text: String,
}

impl RecentEntry for CommandLineHistoryEntry {
    const FILENAME: &'static str = "command-line-history.json";
    const LOG_TARGET: &'static str = "go_to_path::command_line_history";
    const LOG_NAME: &'static str = "command line history";
    const STATE_FILE: crate::state_recovery::StateFile = crate::state_recovery::StateFile::CommandLineHistory;
}

impl RecentItem for CommandLineHistoryEntry {
    fn id(&self) -> &str {
        &self.id
    }

    fn set_id(&mut self, id: String) {
        self.id = id;
    }

    /// The text itself: running the same line twice keeps one row, the newer.
    fn dedupe_key(&self) -> String {
        self.text.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> CommandLineHistoryEntry {
        CommandLineHistoryEntry {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: 1_700_000_000_000,
            text: text.to_string(),
        }
    }

    #[test]
    fn the_same_line_twice_keeps_one_row_on_top() {
        let list = RecentsFile::<CommandLineHistoryEntry>::new();
        for text in ["cd /a", "cd /b", "cd /a"] {
            list.add_at(None, entry(text), MAX_COMMAND_LINE_HISTORY);
        }
        let texts: Vec<String> = list.entries(None).into_iter().map(|e| e.text).collect();
        assert_eq!(texts, ["cd /a", "cd /b"]);
    }

    #[test]
    fn the_list_keeps_the_fifty_newest_lines() {
        let list = RecentsFile::<CommandLineHistoryEntry>::new();
        for i in 0..60 {
            list.add_at(None, entry(&format!("cd /{i}")), MAX_COMMAND_LINE_HISTORY);
        }
        let kept = list.entries(None);
        assert_eq!(kept.len(), MAX_COMMAND_LINE_HISTORY);
        assert_eq!(kept[0].text, "cd /59", "newest first");
        assert_eq!(kept[MAX_COMMAND_LINE_HISTORY - 1].text, "cd /10");
    }

    #[test]
    fn entry_serialization_round_trip() {
        let e = entry("cd ~");
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.contains("\"text\":\"cd ~\""));
        let back: CommandLineHistoryEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(back, e);
    }
}

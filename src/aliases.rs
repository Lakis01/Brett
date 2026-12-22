//! Persistent player alias & FIDE-ID unification across local databases,
//! portals, and online accounts (Lichess / Chess.com).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::online::OnlineSource;
use crate::players::{self, PrepOnlineAccount};
use crate::settings::{config_dir, read_with_backup_json, write_atomic_with_backup};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerAliasEntry {
    pub canonical_name: String,
    pub fide_id: Option<String>,
    pub aliases: Vec<String>,
    pub lichess: Option<String>,
    pub chesscom: Option<String>,
}

impl PlayerAliasEntry {
    fn normalized_fide(&self) -> Option<&str> {
        self.fide_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
    }

    fn matches(&self, name: &str, fide_id: Option<&str>) -> bool {
        if let (Some(a), Some(b)) = (
            self.normalized_fide(),
            fide_id.map(str::trim).filter(|s| !s.is_empty()),
        ) && a == b
        {
            return true;
        }
        let target_trim = name.trim();
        if target_trim.is_empty() {
            return false;
        }
        if let Some(handle) = self.lichess.as_deref().map(str::trim).filter(|s| !s.is_empty())
            && handle.eq_ignore_ascii_case(target_trim)
        {
            return true;
        }
        if let Some(handle) = self.chesscom.as_deref().map(str::trim).filter(|s| !s.is_empty())
            && handle.eq_ignore_ascii_case(target_trim)
        {
            return true;
        }
        let Some(target_key) = players::player_key(target_trim) else {
            return false;
        };
        if players::player_key(&self.canonical_name).as_deref() == Some(target_key.as_str()) {
            return true;
        }
        self.aliases
            .iter()
            .any(|a| players::player_key(a).as_deref() == Some(target_key.as_str()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerAliasBook {
    pub entries: Vec<PlayerAliasEntry>,
}

impl PlayerAliasBook {
    #[must_use]
    pub fn resolve_entry(&self, name: &str, fide_id: Option<&str>) -> Option<&PlayerAliasEntry> {
        // Match FIDE ID first for unambiguous identity across spelling variants.
        if let Some(fid) = fide_id
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
            && let Some(e) = self
                .entries
                .iter()
                .find(|entry| entry.normalized_fide() == Some(fid))
        {
            return Some(e);
        }
        self.entries.iter().find(|entry| entry.matches(name, fide_id))
    }

    #[must_use]
    pub fn canonical_key(&self, name: &str, fide_id: Option<&str>) -> Option<String> {
        let entry = self.resolve_entry(name, fide_id)?;
        players::player_key(&entry.canonical_name)
    }

    #[must_use]
    pub fn all_names_for(&self, name: &str, fide_id: Option<&str>) -> Vec<String> {
        let mut out = Vec::new();
        let mut push_unique = |s: &str| {
            let trimmed = s.trim();
            if !trimmed.is_empty()
                && !out.iter().any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
            {
                out.push(trimmed.to_string());
            }
        };
        if let Some(entry) = self.resolve_entry(name, fide_id) {
            push_unique(&entry.canonical_name);
            for alias in &entry.aliases {
                push_unique(alias);
            }
        }
        push_unique(name);
        out
    }

    #[must_use]
    pub fn linked_online_accounts(
        &self,
        name: &str,
        fide_id: Option<&str>,
    ) -> Vec<PrepOnlineAccount> {
        let Some(entry) = self.resolve_entry(name, fide_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(user) = entry.lichess.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            out.push(PrepOnlineAccount {
                source: OnlineSource::Lichess,
                username: user.to_string(),
                enabled: true,
                filter: players::AccountFilter::default(),
                filter_version: 2,
            });
        }
        if let Some(user) = entry.chesscom.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            out.push(PrepOnlineAccount {
                source: OnlineSource::ChessCom,
                username: user.to_string(),
                enabled: true,
                filter: players::AccountFilter::default(),
                filter_version: 2,
            });
        }
        out
    }

    pub fn upsert_entry(&mut self, entry: PlayerAliasEntry) {
        let canonical = entry.canonical_name.trim().to_string();
        if canonical.is_empty() {
            return;
        }
        let cleaned = PlayerAliasEntry {
            canonical_name: canonical.clone(),
            fide_id: entry
                .fide_id
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            aliases: entry
                .aliases
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            lichess: entry
                .lichess
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            chesscom: entry
                .chesscom
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        };
        if let Some(existing) = self.entries.iter_mut().find(|e| {
            if let (Some(a), Some(b)) = (e.normalized_fide(), cleaned.normalized_fide()) {
                a == b
            } else {
                e.canonical_name.eq_ignore_ascii_case(&canonical)
            }
        }) {
            *existing = cleaned;
        } else {
            self.entries.push(cleaned);
        }
    }

    pub fn remove_entry(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
        }
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let arr: Vec<Value> = self
            .entries
            .iter()
            .map(|e| {
                json!({
                    "canonical_name": e.canonical_name,
                    "fide_id": e.fide_id,
                    "aliases": e.aliases,
                    "lichess": e.lichess,
                    "chesscom": e.chesscom,
                })
            })
            .collect();
        serde_json::to_string_pretty(&arr).unwrap_or_else(|_| "[]".to_string())
    }

    #[must_use]
    pub fn from_json(text: &str) -> Self {
        let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let mut book = Self::default();
        for item in arr {
            let Some(canonical_name) = item
                .get("canonical_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
            else {
                continue;
            };
            let fide_id = item
                .get("fide_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let aliases = item
                .get("aliases")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let lichess = item
                .get("lichess")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let chesscom = item
                .get("chesscom")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            book.entries.push(PlayerAliasEntry {
                canonical_name,
                fide_id,
                aliases,
                lichess,
                chesscom,
            });
        }
        book
    }
}

#[must_use]
pub fn alias_book_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("player_aliases.json"))
}

#[must_use]
pub fn load_alias_book_from(path: &Path) -> PlayerAliasBook {
    read_with_backup_json(path)
        .map(|text| PlayerAliasBook::from_json(&text))
        .unwrap_or_default()
}

#[must_use]
pub fn load_alias_book() -> PlayerAliasBook {
    alias_book_path()
        .map(|p| load_alias_book_from(&p))
        .unwrap_or_default()
}

pub fn save_alias_book_to(path: &Path, book: &PlayerAliasBook) -> anyhow::Result<()> {
    write_atomic_with_backup(path, &book.to_json())
}

pub fn save_alias_book(book: &PlayerAliasBook) -> anyhow::Result<()> {
    let path = alias_book_path()
        .ok_or_else(|| anyhow::anyhow!("No config directory for player aliases"))?;
    save_alias_book_to(&path, book)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_by_fide_id_alias_and_online_handles() {
        let mut book = PlayerAliasBook::default();
        book.upsert_entry(PlayerAliasEntry {
            canonical_name: "Müller, Thomas".to_string(),
            fide_id: Some("1234567".to_string()),
            aliases: vec!["Mueller, Thomas".to_string(), "T. Miller".to_string()],
            lichess: Some("TommyChess".to_string()),
            chesscom: Some("thomas_m".to_string()),
        });

        assert!(book.resolve_entry("Completely Different", Some("1234567")).is_some());
        assert!(book.resolve_entry("Mueller, Thomas", None).is_some());
        assert!(book.resolve_entry("tommychess", None).is_some());
        assert!(book.resolve_entry("THOMAS_M", None).is_some());
        assert!(book.resolve_entry("Unknown, Player", None).is_none());

        let names = book.all_names_for("Mueller, Thomas", None);
        assert!(names.contains(&"Müller, Thomas".to_string()));
        assert!(names.contains(&"T. Miller".to_string()));

        let accounts = book.linked_online_accounts("T. Miller", None);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].source, OnlineSource::Lichess);
        assert_eq!(accounts[0].username, "TommyChess");
        assert_eq!(accounts[1].source, OnlineSource::ChessCom);
        assert_eq!(accounts[1].username, "thomas_m");

        // JSON round-trip.
        let parsed = PlayerAliasBook::from_json(&book.to_json());
        assert_eq!(parsed, book);
    }
}

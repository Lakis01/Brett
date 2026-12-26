//! An editable, ordered view over one or more game sources.
//!
//! The original database is never modified in place. Each visible row is a
//! slot: it either points lazily into the opened database, points lazily into
//! a merged database, or owns a copied game. Reordering slots changes only the
//! session; saving materialises the games in the chosen order.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};

use crate::domain::Game;
use crate::library::{GameLibrary, SharedStr, parse_date_num, parse_result_code};

struct LocalSlot {
    game: Game,
    headers: Vec<(SharedStr, SharedStr)>,
    search: String,
}

struct HeaderOverride {
    headers: Vec<(SharedStr, SharedStr)>,
    search: String,
}

enum SlotSource {
    Primary {
        index: usize,
    },
    External {
        library: Arc<dyn GameLibrary>,
        index: usize,
    },
    Local(Box<LocalSlot>),
}

/// One game row in the editable session.
///
/// Primary and merged database rows point at the source index instead of
/// copying their headers. A multi-million-game ChessBase database would
/// otherwise duplicate every tag pair (and its search text) in memory.
pub struct GameSlot {
    pub id: usize,
    source: SlotSource,
    edited: Option<Box<HeaderOverride>>,
    cached_headers: std::sync::OnceLock<Vec<(SharedStr, SharedStr)>>,
}

impl GameSlot {
    fn primary(id: usize, index: usize) -> Self {
        Self {
            id,
            source: SlotSource::Primary { index },
            edited: None,
            cached_headers: std::sync::OnceLock::new(),
        }
    }

    fn external(id: usize, library: Arc<dyn GameLibrary>, index: usize) -> Self {
        Self {
            id,
            source: SlotSource::External { library, index },
            edited: None,
            cached_headers: std::sync::OnceLock::new(),
        }
    }

    fn local(id: usize, game: Game) -> Self {
        let headers = shared_headers(&game.headers);
        let search = search_text(&headers);
        Self {
            id,
            source: SlotSource::Local(Box::new(LocalSlot {
                game,
                headers,
                search,
            })),
            edited: None,
            cached_headers: std::sync::OnceLock::new(),
        }
    }

    pub fn headers(&self) -> &[(SharedStr, SharedStr)] {
        if let Some(edited) = &self.edited {
            return &edited.headers;
        }
        match &self.source {
            // Primary headers are resolved through `GameList` (single shared
            // Arc); without it only the lazy cache can be served.
            SlotSource::Primary { .. } => {
                self.cached_headers.get().map(Vec::as_slice).unwrap_or(&[])
            }
            SlotSource::External { library, index } => {
                if let Some(game) = library.games().get(*index) {
                    return game.headers();
                }
                self.cached_headers
                    .get_or_init(|| library.game_headers(*index))
                    .as_slice()
            }
            SlotSource::Local(local) => &local.headers,
        }
    }

    /// Primary-aware header resolution via the list's shared library Arc.
    pub fn headers_with<'a>(
        &'a self,
        primary: Option<&'a Arc<dyn GameLibrary>>,
    ) -> &'a [(SharedStr, SharedStr)] {
        if let Some(edited) = &self.edited {
            return &edited.headers;
        }
        match &self.source {
            SlotSource::Primary { index } => {
                if let Some(library) = primary
                    && let Some(game) = library.games().get(*index)
                {
                    return game.headers();
                }
                if let Some(library) = primary {
                    return self
                        .cached_headers
                        .get_or_init(|| library.game_headers(*index))
                        .as_slice();
                }
                self.cached_headers.get().map(Vec::as_slice).unwrap_or(&[])
            }
            _ => self.headers(),
        }
    }

    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers()
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    }

    pub fn white(&self) -> &str {
        self.header("White").unwrap_or("?")
    }

    pub fn black(&self) -> &str {
        self.header("Black").unwrap_or("?")
    }

    pub fn event(&self) -> &str {
        self.header("Event").unwrap_or("?")
    }

    pub fn date(&self) -> &str {
        self.header("Date").unwrap_or("????.??.??")
    }

    pub fn result(&self) -> &str {
        self.header("Result").unwrap_or("*")
    }

    pub fn source_index(&self) -> Option<usize> {
        match &self.source {
            SlotSource::Primary { index, .. } => Some(*index),
            _ => None,
        }
    }

    pub fn is_primary(&self) -> bool {
        matches!(self.source, SlotSource::Primary { .. })
    }

    pub fn has_header_override(&self) -> bool {
        self.edited.is_some()
    }

    fn matches_with(&self, needle: &str, primary: Option<&Arc<dyn GameLibrary>>) -> bool {
        if let Some(edited) = &self.edited {
            return edited.search.contains(needle);
        }
        match &self.source {
            SlotSource::Primary { index } => {
                if let Some(library) = primary {
                    if let Some(game) = library.games().get(*index) {
                        return game.matches(needle);
                    }
                    return self
                        .headers_with(primary)
                        .iter()
                        .any(|(_, v)| v.to_lowercase().contains(needle));
                }
                self.headers()
                    .iter()
                    .any(|(_, v)| v.to_lowercase().contains(needle))
            }
            SlotSource::External { library, index } => {
                if let Some(game) = library.games().get(*index) {
                    return game.matches(needle);
                }
                self.headers()
                    .iter()
                    .any(|(_, v)| v.to_lowercase().contains(needle))
            }
            SlotSource::Local(local) => local.search.contains(needle),
        }
    }

    fn refresh_headers(&mut self, game: &Game) {
        let headers = shared_headers(&game.headers);
        let search = search_text(&headers);
        if let SlotSource::Local(local) = &mut self.source {
            local.headers = headers;
            local.search = search;
            self.edited = None;
        } else {
            self.edited = Some(Box::new(HeaderOverride { headers, search }));
        }
    }
}

fn shared_headers(headers: &[(String, String)]) -> Vec<(SharedStr, SharedStr)> {
    headers
        .iter()
        .map(|(key, value)| {
            (
                SharedStr::from(key.as_str()),
                SharedStr::from(value.as_str()),
            )
        })
        .collect()
}

/// Result of merging one database into another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MergeReport {
    pub added: usize,
    pub skipped: usize,
}

/// Extended report when smart deduplication also enriches existing duplicates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnrichmentReport {
    pub added: usize,
    pub enriched: usize,
    pub skipped: usize,
}

/// Enrich an existing duplicate game with missing headers, `[%clk]`, `[%eval]`,
/// comments, NAGs, or additional mainline moves from `incoming`.
pub fn enrich_game_if_duplicate(existing: &mut Game, incoming: &Game) -> bool {
    crate::players::merge_game_enrichment(existing, incoming)
}

/// The ordered list of rows currently shown in the Games tab.
pub struct GameList {
    primary: Option<Arc<dyn GameLibrary>>,
    slots: Vec<GameSlot>,
    /// Stable slot id -> current position. `usize::MAX` marks a removed row.
    /// A multi-million-game database cannot afford a linear id search on every
    /// board click.
    positions: Vec<usize>,
    /// Primary source index -> stable slot id.
    source_slots: Vec<usize>,
    next_id: usize,
}

impl GameList {
    pub fn empty() -> Self {
        Self {
            primary: None,
            slots: Vec::new(),
            positions: Vec::new(),
            source_slots: Vec::new(),
            next_id: 0,
        }
    }

    pub fn from_library(library: Arc<dyn GameLibrary>) -> Self {
        let len = library.len();
        let mut list = Self {
            primary: Some(library),
            slots: Vec::with_capacity(len),
            positions: (0..len).collect(),
            source_slots: (0..len).collect(),
            next_id: len,
        };
        // No per-slot Arc clone: primary slots hold only the source index and
        // resolve through the single shared `primary` Arc above.
        for index in 0..len {
            list.slots.push(GameSlot::primary(index, index));
        }
        list
    }

    /// Shared primary library Arc (single clone, not one per slot).
    pub fn primary_library(&self) -> Option<&Arc<dyn GameLibrary>> {
        self.primary.as_ref()
    }

    /// Primary-aware headers for a stable slot id.
    pub fn slot_headers(&self, id: usize) -> Option<&[(SharedStr, SharedStr)]> {
        let slot = self.slot(id)?;
        // Extend the borrow of `self` to the returned slice: both `slot` and
        // `primary` borrow from `self`, so this is safe.
        let primary = self.primary.as_ref();
        Some(slot.headers_with(primary))
    }

    fn header_for(&self, id: usize, key: &str) -> Option<String> {
        self.slot_headers(id)?
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.to_string())
    }

    pub fn slot_white(&self, id: usize) -> String {
        self.header_for(id, "White")
            .unwrap_or_else(|| "?".to_string())
    }

    pub fn slot_black(&self, id: usize) -> String {
        self.header_for(id, "Black")
            .unwrap_or_else(|| "?".to_string())
    }

    pub fn slot_event(&self, id: usize) -> String {
        self.header_for(id, "Event")
            .unwrap_or_else(|| "?".to_string())
    }

    pub fn slot_date(&self, id: usize) -> String {
        self.header_for(id, "Date")
            .unwrap_or_else(|| "????.??.??".to_string())
    }

    pub fn slot_result(&self, id: usize) -> String {
        self.header_for(id, "Result")
            .unwrap_or_else(|| "*".to_string())
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn slots(&self) -> &[GameSlot] {
        &self.slots
    }

    pub fn slot(&self, id: usize) -> Option<&GameSlot> {
        let position = *self.positions.get(id)?;
        if position == usize::MAX {
            return None;
        }
        self.slots.get(position)
    }

    pub fn slot_mut(&mut self, id: usize) -> Option<&mut GameSlot> {
        let position = *self.positions.get(id)?;
        if position == usize::MAX {
            return None;
        }
        self.slots.get_mut(position)
    }

    pub fn position_of(&self, id: usize) -> Option<usize> {
        self.positions
            .get(id)
            .copied()
            .filter(|position| *position != usize::MAX)
    }

    pub fn id_at(&self, position: usize) -> Option<usize> {
        self.slots.get(position).map(|slot| slot.id)
    }

    pub fn source_slot(&self, source_index: usize) -> Option<usize> {
        let id = *self.source_slots.get(source_index)?;
        self.position_of(id).map(|_| id)
    }

    pub fn filter(&self, needle: &str) -> Vec<usize> {
        let needle = needle.trim().to_lowercase();
        if needle.is_empty() {
            return self.slots.iter().map(|slot| slot.id).collect();
        }
        let primary = self.primary.as_ref();
        self.slots
            .iter()
            .filter(|slot| slot.matches_with(&needle, primary))
            .map(|slot| slot.id)
            .collect()
    }

    pub fn load(&self, id: usize, edited: &HashMap<usize, Game>) -> Result<Game> {
        if let Some(game) = edited.get(&id) {
            return Ok(game.clone());
        }
        let slot = self
            .slot(id)
            .with_context(|| format!("game row {id} is gone"))?;
        match &slot.source {
            SlotSource::Primary { index } => self
                .primary
                .as_ref()
                .context("no primary database is open")?
                .load(*index)
                .with_context(|| format!("loading source game {}", index + 1)),
            SlotSource::External { library, index } => library
                .load(*index)
                .with_context(|| format!("loading merged game {}", index + 1)),
            SlotSource::Local(local) => Ok(local.game.clone()),
        }
    }

    /// Add one owned game. `insert_at` is a position in the visible order,
    /// where `len()` means append.
    pub fn insert_game(&mut self, game: Game, insert_at: Option<usize>) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.insert_slot(GameSlot::local(id, game), insert_at);
        id
    }

    /// Insert `game` if it is not already present (checked by header candidates
    /// and move prefix). Returns `Some(slot_id)` when added, or `None` when a
    /// duplicate was skipped.
    pub fn insert_game_dedup(
        &mut self,
        game: Game,
        edited: &HashMap<usize, Game>,
        insert_at: Option<usize>,
    ) -> Option<usize> {
        let mut pool = crate::library::StringPool::default();
        let headers = crate::library::intern_headers(game.headers.clone(), &mut pool);
        let candidates = self.duplicate_candidate_ids(&headers);
        for id in candidates {
            if let Ok(existing) = self.load(id, edited)
                && same_game(&existing, &game)
            {
                return None;
            }
        }
        Some(self.insert_game(game, insert_at))
    }

    /// Insert a slice of pre-deduplicated games starting at `insert_at` (or append
    /// when `None`) and return their newly assigned slot IDs.
    pub fn insert_games_batch(
        &mut self,
        games: Vec<Game>,
        mut insert_at: Option<usize>,
    ) -> Vec<usize> {
        let mut ids = Vec::with_capacity(games.len());
        self.slots.reserve(games.len());
        for game in games {
            let id = self.insert_game(game, insert_at);
            ids.push(id);
            if let Some(pos) = insert_at.as_mut() {
                *pos += 1;
            }
        }
        ids
    }

    /// Build a thread-safe snapshot of the list's existing games for fast batch
    /// deduplication without mutating primary lazy header caches.
    pub fn dedup_snapshot(&self, edited: &HashMap<usize, Game>) -> ExistingDedupSnapshot {
        let primary = self.primary.clone();
        let mut extra_by_key: HashMap<String, Vec<Vec<String>>> = HashMap::new();
        let mut untouched_primary = 0usize;

        for slot in &self.slots {
            if let Some(game) = edited.get(&slot.id) {
                let mut pool = crate::library::StringPool::default();
                let headers = crate::library::intern_headers(game.headers.clone(), &mut pool);
                let ml = mainline(game, 12);
                if !ml.is_empty() {
                    extra_by_key
                        .entry(duplicate_key(&headers))
                        .or_default()
                        .push(ml);
                }
                continue;
            }
            if matches!(slot.source, SlotSource::Primary { .. }) && !slot.has_header_override() {
                untouched_primary += 1;
                continue;
            }
            let headers = slot.headers_with(primary.as_ref());
            let key = duplicate_key(headers);
            if let Ok(game) = self.load(slot.id, edited) {
                let ml = mainline(&game, 12);
                if !ml.is_empty() {
                    extra_by_key.entry(key).or_default().push(ml);
                }
            }
        }

        let mut primary_excluded = HashSet::new();
        if let Some(lib) = primary.as_ref()
            && untouched_primary < lib.len()
        {
            let mut present = vec![false; lib.len()];
            for slot in &self.slots {
                if !edited.contains_key(&slot.id)
                    && !slot.has_header_override()
                    && let SlotSource::Primary { index } = slot.source
                    && index < present.len()
                {
                    present[index] = true;
                }
            }
            for (idx, is_present) in present.into_iter().enumerate() {
                if !is_present {
                    primary_excluded.insert(idx);
                }
            }
        }

        ExistingDedupSnapshot {
            primary,
            primary_excluded,
            extra_by_key,
        }
    }

    /// Deduplicate `games` against the list in O(N + M) and insert only unique rows.
    /// Returns `(inserted_ids, skipped_count)`.
    pub fn insert_games_dedup(
        &mut self,
        games: Vec<Game>,
        edited: &HashMap<usize, Game>,
        insert_at: Option<usize>,
    ) -> (Vec<usize>, usize) {
        if games.is_empty() {
            return (Vec::new(), 0);
        }
        let snapshot = self.dedup_snapshot(edited);
        let cancel = AtomicBool::new(false);
        let (unique, skipped) = filter_duplicate_games_against_snapshot(games, &snapshot, &cancel)
            .unwrap_or_else(|_| (Vec::new(), 0));
        let ids = self.insert_games_batch(unique, insert_at);
        (ids, skipped)
    }

    /// Copy an existing row into a new independent row.
    pub fn duplicate_game(
        &mut self,
        source_id: usize,
        edited: &mut HashMap<usize, Game>,
        insert_at: Option<usize>,
    ) -> Result<usize> {
        let game = self.load(source_id, edited)?;
        // Keep the edited copy attached to the source row. Removing it here
        // used to discard the user's changes as soon as a row was duplicated.
        Ok(self.insert_game(game, insert_at))
    }

    /// Append every distinct game from another database. Header candidates are
    /// checked first, then the first moves are compared so two different games
    /// between the same players on the same date are both retained.
    pub fn merge_library(
        &mut self,
        library: Arc<dyn GameLibrary>,
        edited: &HashMap<usize, Game>,
    ) -> Result<MergeReport> {
        let mut report = MergeReport::default();
        let count = library.len();
        if count == 0 {
            return Ok(report);
        }
        let mut incoming_keys = Vec::with_capacity(count);
        for index in 0..count {
            let headers_vec;
            let headers = if let Some(indexed) = library.games().get(index) {
                indexed.headers()
            } else {
                headers_vec = library.game_headers(index);
                &headers_vec
            };
            incoming_keys.push((duplicate_key(headers), headers_date_result(headers)));
        }
        let candidates_map =
            self.duplicate_candidates_batch(incoming_keys.iter().map(|(k, dr)| (k.as_str(), *dr)));

        for (index, (key, _)) in incoming_keys.into_iter().enumerate() {
            if let Some(candidates) = candidates_map.get(&key) {
                let incoming = library
                    .load(index)
                    .with_context(|| format!("loading merged game {}", index + 1))?;
                let mut duplicate = false;
                for &id in candidates {
                    let existing = self.load(id, edited)?;
                    if same_game(&existing, &incoming) {
                        duplicate = true;
                        break;
                    }
                }
                if duplicate {
                    report.skipped += 1;
                    continue;
                }
            }
            let id = self.next_id;
            self.next_id += 1;
            self.push_slot(GameSlot::external(id, library.clone(), index));
            report.added += 1;
        }
        Ok(report)
    }

    /// Append every game from another database lazily. The returned ids are in
    /// source order and can be checked for duplicates by the caller.
    pub fn append_library(&mut self, library: Arc<dyn GameLibrary>) -> Vec<usize> {
        let mut ids = Vec::with_capacity(library.len());
        for index in 0..library.len() {
            let id = self.next_id;
            self.next_id += 1;
            self.push_slot(GameSlot::external(id, library.clone(), index));
            ids.push(id);
        }
        ids
    }

    /// Append a specific subset of game indices from another database lazily.
    /// Returns `(input_pos, slot_id)` pairs for every appended row.
    pub fn append_library_indices(
        &mut self,
        library: Arc<dyn GameLibrary>,
        indices: &[usize],
        edited: &HashMap<usize, Game>,
        deduplicate: bool,
    ) -> Result<Vec<(usize, usize)>> {
        let mut added = Vec::new();
        let candidates_map = if deduplicate && indices.len() > 1 {
            let mut key_dates = Vec::with_capacity(indices.len());
            for &index in indices {
                if index >= library.len() {
                    continue;
                }
                let headers_vec;
                let headers = if let Some(indexed) = library.games().get(index) {
                    indexed.headers()
                } else {
                    headers_vec = library.game_headers(index);
                    &headers_vec
                };
                key_dates.push((duplicate_key(headers), headers_date_result(headers)));
            }
            Some(self.duplicate_candidates_batch(key_dates.iter().map(|(k, dr)| (k.as_str(), *dr))))
        } else {
            None
        };

        for (input_pos, &index) in indices.iter().enumerate() {
            if index >= library.len() {
                continue;
            }
            if deduplicate {
                let headers_vec;
                let headers = if let Some(indexed) = library.games().get(index) {
                    indexed.headers()
                } else {
                    headers_vec = library.game_headers(index);
                    &headers_vec
                };
                let candidates: Vec<usize> = if let Some(map) = candidates_map.as_ref() {
                    map.get(&duplicate_key(headers))
                        .cloned()
                        .unwrap_or_default()
                } else {
                    self.duplicate_candidate_ids(headers)
                };
                if !candidates.is_empty() {
                    let incoming = library
                        .load(index)
                        .with_context(|| format!("loading game {}", index + 1))?;
                    let mut duplicate = false;
                    for id in candidates {
                        let existing = self.load(id, edited)?;
                        if same_game(&existing, &incoming) {
                            duplicate = true;
                            break;
                        }
                    }
                    if duplicate {
                        continue;
                    }
                }
            }
            let id = self.next_id;
            self.next_id += 1;
            self.push_slot(GameSlot::external(id, Arc::clone(&library), index));
            added.push((input_pos, id));
        }
        Ok(added)
    }

    pub fn move_slot(&mut self, id: usize, insertion_index: usize) -> bool {
        let Some(from) = self.position_of(id) else {
            return false;
        };
        let insertion_index = insertion_index.min(self.slots.len());
        let target = if from < insertion_index {
            insertion_index.saturating_sub(1)
        } else {
            insertion_index
        };
        if target == from {
            return false;
        }
        let slot = self.slots.remove(from);
        let target = target.min(self.slots.len());
        self.slots.insert(target, slot);
        let (start, end) = if from < target {
            (from, target)
        } else {
            (target, from)
        };
        for position in start..=end {
            if let Some(slot) = self.slots.get(position) {
                self.positions[slot.id] = position;
            }
        }
        true
    }

    /// Reorder multiple rows to `insertion_index` while preserving their
    /// relative visible order.
    pub fn move_slots(&mut self, ids: &[usize], insertion_index: usize) -> bool {
        let mut selected_pos: Vec<(usize, usize)> = ids
            .iter()
            .filter_map(|&id| self.position_of(id).map(|pos| (pos, id)))
            .collect();
        selected_pos.sort_by_key(|&(pos, _)| pos);
        selected_pos.dedup_by_key(|&mut (_, id)| id);
        if selected_pos.is_empty() {
            return false;
        }
        if selected_pos.len() == 1 {
            return self.move_slot(selected_pos[0].1, insertion_index);
        }

        let insertion_index = insertion_index.min(self.slots.len());
        let before_count = selected_pos
            .iter()
            .filter(|&&(pos, _)| pos < insertion_index)
            .count();
        let selected_set: std::collections::HashSet<usize> =
            selected_pos.iter().map(|&(_, id)| id).collect();

        let original_ids: Vec<usize> = self.slots.iter().map(|s| s.id).collect();
        let mut moving = Vec::with_capacity(selected_pos.len());
        let mut remaining = Vec::with_capacity(self.slots.len().saturating_sub(selected_pos.len()));
        for slot in self.slots.drain(..) {
            if selected_set.contains(&slot.id) {
                moving.push(slot);
            } else {
                remaining.push(slot);
            }
        }
        let insert_at = insertion_index.saturating_sub(before_count).min(remaining.len());
        remaining.splice(insert_at..insert_at, moving);
        let changed = remaining
            .iter()
            .map(|s| s.id)
            .ne(original_ids.iter().copied());
        self.slots = remaining;
        if changed {
            for (position, slot) in self.slots.iter().enumerate() {
                self.positions[slot.id] = position;
            }
        }
        changed
    }

    /// Merge or append every row from `source` into `self`, keeping unedited
    /// library-backed rows lazy.
    pub fn merge_from_session(
        &mut self,
        source: &GameList,
        source_edited: &HashMap<usize, Game>,
        target_edited: &HashMap<usize, Game>,
        deduplicate: bool,
    ) -> Result<MergeReport> {
        let mut report = MergeReport::default();
        let source_primary = source.primary.as_ref();
        let candidates_map = if deduplicate && source.slots.len() > 1 {
            let mut key_dates = Vec::with_capacity(source.slots.len());
            for slot in &source.slots {
                if let Some(edited_game) = source_edited.get(&slot.id) {
                    let mut pool = crate::library::StringPool::default();
                    let hdrs =
                        crate::library::intern_headers(edited_game.headers.clone(), &mut pool);
                    key_dates.push((duplicate_key(&hdrs), headers_date_result(&hdrs)));
                } else {
                    let hdrs = slot.headers_with(source_primary);
                    key_dates.push((duplicate_key(hdrs), headers_date_result(hdrs)));
                }
            }
            Some(self.duplicate_candidates_batch(key_dates.iter().map(|(k, dr)| (k.as_str(), *dr))))
        } else {
            None
        };

        for slot in &source.slots {
            if let Some(edited_game) = source_edited.get(&slot.id) {
                if deduplicate {
                    let candidates: Vec<usize> = if let Some(map) = candidates_map.as_ref() {
                        let mut pool = crate::library::StringPool::default();
                        let hdrs =
                            crate::library::intern_headers(edited_game.headers.clone(), &mut pool);
                        map.get(&duplicate_key(&hdrs)).cloned().unwrap_or_default()
                    } else {
                        let mut pool = crate::library::StringPool::default();
                        let hdrs =
                            crate::library::intern_headers(edited_game.headers.clone(), &mut pool);
                        self.duplicate_candidate_ids(&hdrs)
                    };
                    let mut duplicate = false;
                    for id in candidates {
                        let existing = self.load(id, target_edited)?;
                        if same_game(&existing, edited_game) {
                            duplicate = true;
                            break;
                        }
                    }
                    if !duplicate {
                        self.insert_game(edited_game.clone(), None);
                        report.added += 1;
                    } else {
                        report.skipped += 1;
                    }
                } else {
                    self.insert_game(edited_game.clone(), None);
                    report.added += 1;
                }
                continue;
            }
            if deduplicate {
                let headers = slot.headers_with(source_primary);
                let candidates: Vec<usize> = if let Some(map) = candidates_map.as_ref() {
                    map.get(&duplicate_key(headers))
                        .cloned()
                        .unwrap_or_default()
                } else {
                    self.duplicate_candidate_ids(headers)
                };
                if !candidates.is_empty() {
                    let incoming = source.load(slot.id, source_edited)?;
                    let mut duplicate = false;
                    for id in candidates {
                        let existing = self.load(id, target_edited)?;
                        if same_game(&existing, &incoming) {
                            duplicate = true;
                            break;
                        }
                    }
                    if duplicate {
                        report.skipped += 1;
                        continue;
                    }
                }
            }
            let id = self.next_id;
            self.next_id += 1;
            let new_slot = match &slot.source {
                SlotSource::Primary { index } => {
                    let lib = source_primary
                        .context("source primary database missing")?
                        .clone();
                    GameSlot::external(id, lib, *index)
                }
                SlotSource::External { library, index } => {
                    GameSlot::external(id, library.clone(), *index)
                }
                SlotSource::Local(local) => GameSlot::local(id, local.game.clone()),
            };
            self.push_slot(new_slot);
            report.added += 1;
        }
        Ok(report)
    }

    pub fn remove(&mut self, id: usize) -> Option<GameSlot> {
        let position = self.position_of(id)?;
        let slot = self.slots.remove(position);
        self.positions[id] = usize::MAX;
        for (position, slot) in self.slots.iter().enumerate().skip(position) {
            self.positions[slot.id] = position;
        }
        if let Some(source) = slot.source_index()
            && let Some(mapped) = self.source_slots.get_mut(source)
            && *mapped == id
        {
            *mapped = usize::MAX;
        }
        Some(slot)
    }

    pub fn update_headers(&mut self, id: usize, game: &Game) {
        if let Some(slot) = self.slot_mut(id) {
            slot.refresh_headers(game);
        }
    }

    /// Resolve the active ChessBase / Mega medals bitmask for `id` in O(1).
    pub fn slot_medals(&self, id: usize, edited: &HashMap<usize, Game>) -> u16 {
        if let Some(game) = edited.get(&id) {
            return crate::library::medals::from_game(game);
        }
        let Some(slot) = self.slot(id) else {
            return 0;
        };
        if let Some(override_hdrs) = &slot.edited {
            return crate::library::medals::from_headers(&override_hdrs.headers);
        }
        match &slot.source {
            SlotSource::Primary { index } => self
                .primary
                .as_ref()
                .map_or(0, |lib| lib.game_record_meta(*index).medals),
            SlotSource::External { library, index } => library.game_record_meta(*index).medals,
            SlotSource::Local(local) => crate::library::medals::from_headers(&local.headers),
        }
    }

    /// Sort slots in place using a comparator over slot IDs and rebuild the O(1) position lookup.
    pub fn sort_slots_by<F>(&mut self, mut cmp: F)
    where
        F: FnMut(usize, usize) -> std::cmp::Ordering,
    {
        self.slots.sort_by(|a, b| cmp(a.id, b.id));
        for (position, slot) in self.slots.iter().enumerate() {
            if slot.id >= self.positions.len() {
                self.positions.resize(slot.id + 1, usize::MAX);
            }
            self.positions[slot.id] = position;
        }
    }

    fn insert_slot(&mut self, slot: GameSlot, insert_at: Option<usize>) {
        let id = slot.id;
        let at = insert_at.unwrap_or(self.slots.len()).min(self.slots.len());
        self.positions.resize(self.next_id.max(id + 1), usize::MAX);
        self.slots.insert(at, slot);
        for (position, slot) in self.slots.iter().enumerate().skip(at) {
            self.positions[slot.id] = position;
        }
    }

    fn push_slot(&mut self, slot: GameSlot) {
        let id = slot.id;
        self.positions.resize(self.next_id.max(id + 1), usize::MAX);
        self.slots.push(slot);
        self.positions[id] = self.slots.len() - 1;
    }
}

/// Header-based duplicate candidates. Names are compared order-insensitively
/// and transliterated so `Müller, Jörg` matches `Joerg Mueller`, and a Cyrillic
/// spelling can match its Latin transliteration. Date and result must also
/// agree; callers can verify the moves before rejecting a game.
/// NOTE: for primary-backed slots use `GameList::duplicate_candidate_ids`,
/// which resolves headers through the shared library Arc.
pub fn duplicate_candidates(slots: &[GameSlot], headers: &[(SharedStr, SharedStr)]) -> Vec<usize> {
    let key = duplicate_key(headers);
    slots
        .iter()
        .filter(|slot| duplicate_key(slot.headers()) == key)
        .map(|slot| slot.id)
        .collect()
}

impl GameList {
    /// Primary-aware duplicate candidates (single shared Arc, no per-slot clone).
    pub fn duplicate_candidate_ids(&self, headers: &[(SharedStr, SharedStr)]) -> Vec<usize> {
        let key = duplicate_key(headers);
        let primary = self.primary.as_ref();
        self.slots
            .iter()
            .filter(|slot| duplicate_key(slot.headers_with(primary)) == key)
            .map(|slot| slot.id)
            .collect()
    }

    /// Single-pass O(N) duplicate candidate lookup across many incoming keys.
    /// Uses `game_record_meta` to skip reading headers on untouched primary slots
    /// whose `(date_num, result)` cannot match any incoming key.
    fn duplicate_candidates_batch<'a>(
        &self,
        incoming: impl IntoIterator<Item = (&'a str, (u32, u8))>,
    ) -> HashMap<String, Vec<usize>> {
        let mut wanted_keys: HashSet<String> = HashSet::new();
        let mut date_results: HashSet<(u32, u8)> = HashSet::new();
        let mut partial_year_results: HashSet<(u16, u8)> = HashSet::new();
        let mut all_year_results: HashSet<(u16, u8)> = HashSet::new();

        for (key, (date_num, result)) in incoming {
            wanted_keys.insert(key.to_string());
            date_results.insert((date_num, result));
            let year = (date_num / 10_000) as u16;
            all_year_results.insert((year, result));
            if date_num == 0 || date_num % 100 == 0 {
                partial_year_results.insert((year, result));
            }
        }

        let mut out: HashMap<String, Vec<usize>> = HashMap::new();
        if wanted_keys.is_empty() {
            return out;
        }
        let primary = self.primary.as_ref();
        for slot in &self.slots {
            if let Some(lib) = primary
                && !slot.has_header_override()
                && let SlotSource::Primary { index } = slot.source
            {
                let meta = lib.game_record_meta(index);
                let date_matches = date_results.contains(&(meta.date_num, meta.result))
                    || partial_year_results.contains(&(meta.year, meta.result))
                    || ((meta.date_num == 0 || meta.date_num % 100 == 0)
                        && all_year_results.contains(&(meta.year, meta.result)));
                if !date_matches {
                    continue;
                }
            }
            let key = duplicate_key(slot.headers_with(primary));
            if wanted_keys.contains(&key) {
                out.entry(key).or_default().push(slot.id);
            }
        }
        out
    }
}

/// Thread-safe snapshot of a `GameList`'s existing games for fast off-UI-thread
/// batch deduplication (such as TWIC imports into large 2CBH databases).
pub struct ExistingDedupSnapshot {
    primary: Option<Arc<dyn GameLibrary>>,
    primary_excluded: HashSet<usize>,
    extra_by_key: HashMap<String, Vec<Vec<String>>>,
}

fn game_date_result(game: &Game) -> (u32, u8) {
    let date = game.header("Date").unwrap_or("");
    let result = game.header("Result").unwrap_or("*");
    (parse_date_num(date), parse_result_code(result))
}

fn headers_date_result(headers: &[(SharedStr, SharedStr)]) -> (u32, u8) {
    let header = |key: &str| {
        headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
            .unwrap_or("")
    };
    (
        parse_date_num(header("Date")),
        parse_result_code(header("Result")),
    )
}

/// Filter `games` against `snapshot` and intra-batch duplicates in O(N + M).
/// Returns `(unique_games, skipped_count)`.
pub fn filter_duplicate_games_against_snapshot(
    games: Vec<Game>,
    snapshot: &ExistingDedupSnapshot,
    cancel: &AtomicBool,
) -> Result<(Vec<Game>, usize)> {
    if games.is_empty() {
        return Ok((Vec::new(), 0));
    }

    struct Candidate {
        game: Game,
        ml: Vec<String>,
        skipped: bool,
    }

    let mut candidates = Vec::with_capacity(games.len());
    let mut intra_batch: HashMap<String, Vec<Vec<String>>> = HashMap::new();
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    let mut date_results: HashSet<(u32, u8)> = HashSet::new();
    let mut partial_year_results: HashSet<(u16, u8)> = HashSet::new();
    let mut all_year_results: HashSet<(u16, u8)> = HashSet::new();
    let mut remaining_against_primary = 0usize;
    let mut skipped = 0usize;

    for game in games {
        if cancel.load(Ordering::Relaxed) {
            bail!("Deduplication cancelled.");
        }
        let mut pool = crate::library::StringPool::default();
        let headers = crate::library::intern_headers(game.headers.clone(), &mut pool);
        let key = duplicate_key(&headers);
        let ml = mainline(&game, 12);

        let is_intra_dup = !ml.is_empty()
            && intra_batch
                .get(&key)
                .is_some_and(|existing| existing.iter().any(|e| e == &ml));
        let is_extra_dup = !is_intra_dup
            && !ml.is_empty()
            && snapshot
                .extra_by_key
                .get(&key)
                .is_some_and(|existing| existing.iter().any(|e| e == &ml));

        if is_intra_dup || is_extra_dup {
            skipped += 1;
            candidates.push(Candidate {
                game,
                ml,
                skipped: true,
            });
            continue;
        }

        if !ml.is_empty() {
            intra_batch.entry(key.clone()).or_default().push(ml.clone());
        }
        let (date_num, result_code) = game_date_result(&game);
        date_results.insert((date_num, result_code));
        let year = (date_num / 10_000) as u16;
        all_year_results.insert((year, result_code));
        if date_num == 0 || date_num % 100 == 0 {
            partial_year_results.insert((year, result_code));
        }

        let idx = candidates.len();
        by_key.entry(key).or_default().push(idx);
        remaining_against_primary += 1;
        candidates.push(Candidate {
            game,
            ml,
            skipped: false,
        });
    }

    if remaining_against_primary > 0
        && let Some(lib) = snapshot.primary.as_ref()
    {
        let total = lib.len();
        for idx in 0..total {
            if idx & 4095 == 0 {
                if cancel.load(Ordering::Relaxed) {
                    bail!("Deduplication cancelled.");
                }
                if remaining_against_primary == 0 {
                    break;
                }
            }
            if snapshot.primary_excluded.contains(&idx) {
                continue;
            }
            let meta = lib.game_record_meta(idx);
            let date_matches = date_results.contains(&(meta.date_num, meta.result))
                || partial_year_results.contains(&(meta.year, meta.result))
                || ((meta.date_num == 0 || meta.date_num % 100 == 0)
                    && all_year_results.contains(&(meta.year, meta.result)));
            if !date_matches {
                continue;
            }
            let hdrs_vec;
            let hdrs = if let Some(g) = lib.games().get(idx) {
                g.headers()
            } else {
                hdrs_vec = lib.game_headers(idx);
                &hdrs_vec
            };
            let key = duplicate_key(hdrs);
            let Some(cand_indices) = by_key.get(&key) else {
                continue;
            };
            if cand_indices.iter().all(|&ci| candidates[ci].skipped) {
                continue;
            }
            if let Ok(existing) = lib.load(idx) {
                let existing_ml = mainline(&existing, 12);
                if !existing_ml.is_empty() {
                    for &ci in cand_indices {
                        let cand = &mut candidates[ci];
                        if !cand.skipped && cand.ml == existing_ml {
                            cand.skipped = true;
                            skipped += 1;
                            remaining_against_primary = remaining_against_primary.saturating_sub(1);
                        }
                    }
                }
            }
        }
    }

    let unique = candidates
        .into_iter()
        .filter(|c| !c.skipped)
        .map(|c| c.game)
        .collect();
    Ok((unique, skipped))
}

fn duplicate_key(headers: &[(SharedStr, SharedStr)]) -> String {
    let header = |key: &str| {
        headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
            .unwrap_or("")
    };
    format!(
        "{}|{}|{}|{}",
        normalized_name(header("White")),
        normalized_name(header("Black")),
        header("Date"),
        header("Result")
    )
}

/// Normalise a player name for duplicate detection.
pub fn normalized_name(name: &str) -> String {
    let mut words: Vec<String> = name
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(normalize_word)
        .filter(|word| !word.is_empty())
        .collect();
    words.sort();
    words.join(" ")
}

fn normalize_word(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for ch in word.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        match lower {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            'á' | 'à' | 'â' | 'å' | 'ã' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' => out.push('i'),
            'ó' | 'ò' | 'ô' | 'õ' | 'ø' => out.push('o'),
            'ú' | 'ù' | 'û' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'ý' | 'ÿ' => out.push('y'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'đ' => out.push('d'),
            'ł' => out.push('l'),
            'ž' => out.push('z'),
            'š' => out.push('s'),
            'č' => out.push('c'),
            'ř' => out.push('r'),
            // Common Cyrillic transliteration. This intentionally covers the
            // letters that occur in chess player names rather than attempting
            // a language-specific scholarly scheme.
            'а' => out.push('a'),
            'б' => out.push('b'),
            'в' => out.push('v'),
            'г' => out.push('g'),
            'д' => out.push('d'),
            'е' | 'ё' => out.push('e'),
            'ж' => out.push_str("zh"),
            'з' => out.push('z'),
            'и' => out.push('i'),
            'й' => out.push('i'),
            'к' => out.push('k'),
            'л' => out.push('l'),
            'м' => out.push('m'),
            'н' => out.push('n'),
            'о' => out.push('o'),
            'п' => out.push('p'),
            'р' => out.push('r'),
            'с' => out.push('s'),
            'т' => out.push('t'),
            'у' => out.push('u'),
            'ф' => out.push('f'),
            'х' => out.push_str("kh"),
            'ц' => out.push_str("ts"),
            'ч' => out.push_str("ch"),
            'ш' => out.push_str("sh"),
            'щ' => out.push_str("shch"),
            'ъ' | 'ь' => {}
            'ы' => out.push('y'),
            'э' => out.push('e'),
            'ю' => out.push_str("yu"),
            'я' => out.push_str("ya"),
            _ if lower.is_ascii_alphanumeric() => out.push(lower),
            _ => {}
        }
    }
    out
}

fn search_text(headers: &[(SharedStr, SharedStr)]) -> String {
    let mut search = String::with_capacity(128);
    for key in ["White", "Black", "Event", "Site", "Date", "ECO", "Opening"] {
        if let Some((_, value)) = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
        {
            search.push_str(&value.to_lowercase());
            search.push(' ');
        }
    }
    search
}

/// Verify that two games have a matching move prefix. Used after the header
/// key matches, so games between the same players on the same date are only
/// rejected when their moves really agree.
pub fn same_game(a: &Game, b: &Game) -> bool {
    let a = mainline(a, 12);
    let b = mainline(b, 12);
    !a.is_empty() && a == b
}

fn mainline(game: &Game, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut node = 0usize;
    while out.len() < limit {
        let Some(&child) = game.nodes[node].children.first() else {
            break;
        };
        let Some(ply) = &game.nodes[child].mv else {
            break;
        };
        out.push(ply.uci.clone());
        node = child;
    }
    out
}

/// The function used by a full database merge. It returns the first clean
/// duplicate, or `None` when all candidate rows are distinct.
pub fn find_duplicate(
    list: &GameList,
    headers: &[(SharedStr, SharedStr)],
    game: &Game,
    edited: &HashMap<usize, Game>,
) -> Result<Option<usize>> {
    for id in list.duplicate_candidate_ids(headers) {
        let existing = list.load(id, edited)?;
        if same_game(&existing, game) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Development guard: a save routine must never write a slot twice by mistake.
pub fn ensure_unique_ids(list: &GameList) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for slot in list.slots() {
        if !seen.insert(slot.id) {
            bail!("internal error: duplicate game row id {}", slot.id);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::PgnLibrary;

    fn game(white: &str, black: &str, date: &str, san: &str) -> Game {
        let pgn = format!(
            "[Event \"Test\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n[Date \"{date}\"]\n[Result \"1-0\"]\n\n{san} 1-0\n"
        );
        let mut parsed = crate::domain::parse_pgn(pgn.as_bytes()).unwrap();
        parsed.remove(0)
    }

    #[test]
    fn names_ignore_order_umlauts_and_cyrillic() {
        assert_eq!(
            normalized_name("Müller, Jörg"),
            normalized_name("Joerg Mueller")
        );
        assert_eq!(
            normalized_name("Tal, Mikhail"),
            normalized_name("Mikhail Tal")
        );
        assert_eq!(
            normalized_name("Михаил Таль"),
            normalized_name("Mikhail Tal")
        );
        assert_ne!(
            normalized_name("Mikhail Tal"),
            normalized_name("Mikhail Botvinnik")
        );
    }

    #[test]
    fn duplicate_candidates_require_the_same_pair_date_and_result() {
        let mut list = GameList::empty();
        let first = list.insert_game(
            game("Müller, Jörg", "Tal, Mikhail", "1970.01.01", "1. e4 e5"),
            None,
        );
        let second = list.insert_game(
            game("Joerg Mueller", "Mikhail Tal", "1970.01.01", "1. d4 d5"),
            None,
        );
        let other = game("Other", "Player", "1970.01.01", "1. c4 c5");
        let mut candidates = duplicate_candidates(list.slots(), &shared_headers(&other.headers));
        assert!(candidates.is_empty());
        candidates = duplicate_candidates(list.slots(), list.slot(first).unwrap().headers());
        assert_eq!(candidates, vec![first, second]);
        assert!(
            find_duplicate(
                &list,
                list.slot(second).unwrap().headers(),
                &game("Joerg Mueller", "Mikhail Tal", "1970.01.01", "1. d4 d5"),
                &HashMap::new()
            )
            .unwrap()
            .is_some()
        );
    }

    #[test]
    fn move_prefix_distinguishes_same_header_key() {
        let a = game("A", "B", "2020.01.01", "1. e4 e5 2. Nf3");
        let b = game("A", "B", "2020.01.01", "1. e4 e5 2. Bc4");
        let c = game("A", "B", "2020.01.01", "1. e4 e5 2. Nf3");
        assert!(!same_game(&a, &b));
        assert!(same_game(&a, &c));
    }

    #[test]
    fn slots_can_be_reordered_without_changing_ids() {
        let mut list = GameList::empty();
        let a = list.insert_game(game("A", "B", "2020.01.01", "1. e4"), None);
        let b = list.insert_game(game("C", "D", "2020.01.01", "1. d4"), None);
        let c = list.insert_game(game("E", "F", "2020.01.01", "1. c4"), None);
        assert!(list.move_slot(c, 0));
        assert_eq!(
            list.slots().iter().map(|slot| slot.id).collect::<Vec<_>>(),
            vec![c, a, b]
        );
        assert_eq!(list.slot(c).unwrap().white(), "E");
        assert!(list.remove(a).is_some());
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn source_backed_slots_keep_headers_and_positions_after_reordering() {
        let path = std::env::temp_dir().join(format!(
            "brett-session-lazy-{}-{}.pgn",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace(':', "_")
        ));
        let pgn = concat!(
            "[Event \"Test\"]\n[White \"Alpha\"]\n[Black \"Beta\"]\n",
            "[Date \"2020.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n",
            "[Event \"Test\"]\n[White \"Gamma\"]\n[Black \"Delta\"]\n",
            "[Date \"2020.01.02\"]\n[Result \"0-1\"]\n\n1. d4 d5 0-1\n\n",
            "[Event \"Test\"]\n[White \"Epsilon\"]\n[Black \"Zeta\"]\n",
            "[Date \"2020.01.03\"]\n[Result \"1/2-1/2\"]\n\n1. c4 c5 1/2-1/2\n"
        );
        std::fs::write(&path, pgn).unwrap();
        let library: Arc<dyn GameLibrary> = Arc::new(PgnLibrary::build(&path).unwrap());
        let mut list = GameList::from_library(library);

        assert_eq!(list.slot_white(0), "Alpha");
        assert_eq!(list.source_slot(1), Some(1));

        assert!(list.move_slot(2, 0));
        assert_eq!(list.position_of(2), Some(0));
        assert_eq!(list.slot_white(2), "Epsilon");
        assert_eq!(list.slot_white(0), "Alpha");
        assert_eq!(list.source_slot(0), Some(0));
        assert_eq!(list.source_slot(2), Some(2));

        assert!(list.remove(1).is_some());
        assert!(list.slot(1).is_none());
        assert!(list.source_slot(1).is_none());
        assert_eq!(list.slot_white(2), "Epsilon");

        let inserted = list.insert_game(game("Local", "Row", "2020.01.04", "1. e4"), Some(0));
        assert_eq!(list.position_of(inserted), Some(0));
        assert_eq!(list.slot(inserted).unwrap().white(), "Local");
        assert_eq!(list.slot_white(2), "Epsilon");

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn duplicating_an_edited_row_keeps_the_source_edits() {
        let mut list = GameList::empty();
        let source = list.insert_game(
            game("Müller, Jörg", "Tal, Mikhail", "1970.01.01", "1. e4 e5"),
            None,
        );
        let mut edited = HashMap::new();
        let mut changed = list.load(source, &HashMap::new()).unwrap();
        changed
            .headers
            .iter_mut()
            .find(|(name, _)| name.eq_ignore_ascii_case("Event"))
            .unwrap()
            .1 = "Edited event".to_string();
        edited.insert(source, changed);

        let duplicate = list.duplicate_game(source, &mut edited, None).unwrap();
        assert!(edited.contains_key(&source));
        assert_eq!(
            list.load(source, &edited).unwrap().header("Event"),
            Some("Edited event")
        );
        assert_eq!(
            list.load(duplicate, &edited).unwrap().header("Event"),
            Some("Edited event")
        );
        assert_ne!(source, duplicate);
    }

    #[test]
    fn merge_library_skips_duplicates_but_keeps_distinct_games() {
        let path = std::env::temp_dir().join(format!(
            "brett-session-merge-{}-{}.pgn",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace(':', "_")
        ));
        let source_pgn = concat!(
            "[Event \"Test\"]\n[White \"Joerg Mueller\"]\n[Black \"Mikhail Tal\"]\n",
            "[Date \"1970.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n",
            "[Event \"Test\"]\n[White \"Müller, Jörg\"]\n[Black \"Tal, Mikhail\"]\n",
            "[Date \"1970.01.01\"]\n[Result \"1-0\"]\n\n1. d4 d5 1-0\n"
        );
        std::fs::write(&path, source_pgn).unwrap();
        let library: Arc<dyn GameLibrary> = Arc::new(PgnLibrary::build(&path).unwrap());

        let mut list = GameList::empty();
        list.insert_game(
            game("Müller, Jörg", "Tal, Mikhail", "1970.01.01", "1. e4 e5"),
            None,
        );
        let report = list.merge_library(library, &HashMap::new()).unwrap();
        assert_eq!(
            report,
            MergeReport {
                added: 1,
                skipped: 1
            }
        );
        assert_eq!(list.len(), 2);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn move_slots_preserves_relative_order_and_positions() {
        let mut list = GameList::empty();
        let a = list.insert_game(game("A", "B", "2020.01.01", "1. e4"), None);
        let b = list.insert_game(game("C", "D", "2020.01.01", "1. d4"), None);
        let c = list.insert_game(game("E", "F", "2020.01.01", "1. c4"), None);
        let d = list.insert_game(game("G", "H", "2020.01.01", "1. Nf3"), None);

        assert!(list.move_slots(&[d, b], 0));
        assert_eq!(
            list.slots().iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![b, d, a, c]
        );
        for (pos, slot) in list.slots().iter().enumerate() {
            assert_eq!(list.position_of(slot.id), Some(pos));
        }
    }

    #[test]
    fn merge_from_session_supports_dedup_and_append_all() {
        let mut src = GameList::empty();
        src.insert_game(game("A", "B", "2020.01.01", "1. e4 e5"), None);
        src.insert_game(game("C", "D", "2020.01.01", "1. d4 d5"), None);

        let mut dst = GameList::empty();
        dst.insert_game(game("A", "B", "2020.01.01", "1. e4 e5"), None);

        let dedup = dst
            .merge_from_session(&src, &HashMap::new(), &HashMap::new(), true)
            .unwrap();
        assert_eq!(
            dedup,
            MergeReport {
                added: 1,
                skipped: 1
            }
        );
        assert_eq!(dst.len(), 2);

        let append = dst
            .merge_from_session(&src, &HashMap::new(), &HashMap::new(), false)
            .unwrap();
        assert_eq!(
            append,
            MergeReport {
                added: 2,
                skipped: 0
            }
        );
        assert_eq!(dst.len(), 4);
    }

    #[test]
    fn append_library_indices_appends_subset_with_optional_dedup() {
        let path = std::env::temp_dir().join(format!(
            "brett-session-indices-{}-{}.pgn",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace(':', "_")
        ));
        let source_pgn = concat!(
            "[Event \"T\"]\n[White \"Alpha\"]\n[Black \"Beta\"]\n[Date \"2024.01.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n\n",
            "[Event \"T\"]\n[White \"Gamma\"]\n[Black \"Delta\"]\n[Date \"2024.01.02\"]\n[Result \"0-1\"]\n\n1. d4 d5 2. c4 e6 0-1\n\n",
            "[Event \"T\"]\n[White \"Epsilon\"]\n[Black \"Zeta\"]\n[Date \"2024.01.03\"]\n[Result \"1/2-1/2\"]\n\n1. c4 c5 2. Nc3 Nc6 1/2-1/2\n"
        );
        std::fs::write(&path, source_pgn).unwrap();
        let lib: Arc<dyn GameLibrary> = Arc::new(PgnLibrary::build(&path).unwrap());

        let mut list = GameList::empty();
        let added = list
            .append_library_indices(Arc::clone(&lib), &[2, 0], &HashMap::new(), false)
            .unwrap();
        assert_eq!(added.len(), 2);
        assert_eq!(list.len(), 2);
        assert_eq!(list.slot_white(added[0].1), "Epsilon");
        assert_eq!(list.slot_white(added[1].1), "Alpha");

        // Deduplicated append skips index 0 (already present) and adds index 1
        let dedup_added = list
            .append_library_indices(Arc::clone(&lib), &[0, 1], &HashMap::new(), true)
            .unwrap();
        assert_eq!(dedup_added.len(), 1);
        assert_eq!(dedup_added[0].0, 1);
        assert_eq!(list.slot_white(dedup_added[0].1), "Gamma");
        assert_eq!(list.len(), 3);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn sort_slots_by_reorders_and_updates_positions_consistently() {
        let mut list = GameList::empty();
        let make = |white: &str| {
            crate::domain::parse_pgn(
                format!("[White \"{white}\"]\n[Black \"Opp\"]\n[Result \"*\"]\n\n1. e4 e5 *\n")
                    .as_bytes(),
            )
            .unwrap()
            .remove(0)
        };
        let id_c = list.insert_game(make("Charlie"), None);
        let id_a = list.insert_game(make("Alpha"), None);
        let id_b = list.insert_game(make("Bravo"), None);

        let names: HashMap<usize, String> = [id_c, id_a, id_b]
            .into_iter()
            .map(|id| (id, list.slot_white(id)))
            .collect();
        list.sort_slots_by(|lhs, rhs| names[&lhs].cmp(&names[&rhs]));
        assert_eq!(list.id_at(0), Some(id_a));
        assert_eq!(list.id_at(1), Some(id_b));
        assert_eq!(list.id_at(2), Some(id_c));
        assert_eq!(list.position_of(id_a), Some(0));
        assert_eq!(list.position_of(id_b), Some(1));
        assert_eq!(list.position_of(id_c), Some(2));
    }

    #[test]
    fn snapshot_batch_dedup_skips_exact_duplicates_and_keeps_distinct_moves() {
        let path = std::env::temp_dir().join(format!(
            "brett-session-snapshot-{}-{}.pgn",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace(':', "_")
        ));
        let base_pgn = concat!(
            "[Event \"T1\"]\n[White \"Carlsen, Magnus\"]\n[Black \"Nakamura, Hikaru\"]\n[Date \"2026.05.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n\n",
            "[Event \"T2\"]\n[White \"Gukesh, D\"]\n[Black \"Praggnanandhaa, R\"]\n[Date \"2026.05.02\"]\n[Result \"1/2-1/2\"]\n\n1. d4 Nf6 1/2-1/2\n"
        );
        std::fs::write(&path, base_pgn).unwrap();
        let lib: Arc<dyn GameLibrary> = Arc::new(PgnLibrary::build(&path).unwrap());
        let list = GameList::from_library(lib);
        let snapshot = list.dedup_snapshot(&HashMap::new());

        let incoming_pgn = concat!(
            // Duplicate of game 1
            "[Event \"TWIC\"]\n[White \"Carlsen, Magnus\"]\n[Black \"Nakamura, Hikaru\"]\n[Date \"2026.05.01\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n\n",
            // Different moves on same date/players -> should be kept
            "[Event \"TWIC\"]\n[White \"Carlsen, Magnus\"]\n[Black \"Nakamura, Hikaru\"]\n[Date \"2026.05.01\"]\n[Result \"1-0\"]\n\n1. d4 d5 2. c4 e6 1-0\n\n",
            // Duplicate within the same incoming batch -> second one skipped
            "[Event \"TWIC\"]\n[White \"Carlsen, Magnus\"]\n[Black \"Nakamura, Hikaru\"]\n[Date \"2026.05.01\"]\n[Result \"1-0\"]\n\n1. d4 d5 2. c4 e6 1-0\n\n",
            // Brand new game -> kept
            "[Event \"TWIC\"]\n[White \"Keymer, Vincent\"]\n[Black \"Abdusattorov, Nodirbek\"]\n[Date \"2026.05.03\"]\n[Result \"0-1\"]\n\n1. c4 e5 0-1\n"
        );
        let incoming = crate::domain::parse_pgn(incoming_pgn.as_bytes()).unwrap();
        let cancel = AtomicBool::new(false);
        let (unique, skipped) =
            filter_duplicate_games_against_snapshot(incoming, &snapshot, &cancel).unwrap();
        assert_eq!(skipped, 2);
        assert_eq!(unique.len(), 2);
        assert_eq!(unique[0].header("White"), Some("Carlsen, Magnus"));
        assert_eq!(unique[1].header("White"), Some("Keymer, Vincent"));

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn move_slots_downward_places_item_at_expected_index() {
        let mut list = GameList::empty();
        let ids: Vec<usize> = ["A", "B", "C", "D"]
            .into_iter()
            .map(|w| {
                let mut g = Game::default();
                g.set_header("White", w.to_string());
                list.insert_game(g, None)
            })
            .collect();
        // Move slot 0 ("A") to insertion index 3 (before "D"): expected ["B", "C", "A", "D"].
        list.move_slots(&[ids[0]], 3);
        let order: Vec<usize> = (0..list.len()).filter_map(|i| list.id_at(i)).collect();
        assert_eq!(order, vec![ids[1], ids[2], ids[0], ids[3]]);
    }
}

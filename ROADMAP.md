# Brett Roadmap

This roadmap tracks what is planned, in progress, and already released for **Brett** — a free, open-source pure-Rust chess preparation and database suite.

> [!TIP]
> **Suggest a Feature or Help Shape the Roadmap (No Coding Required)**
>
> Ideas, bug lists, and chess-domain feedback from tournament and club players directly drive priorities:
> - **[Suggest a Feature](https://github.com/Lakis01/Brett/issues/new?template=feature_request.yml)** — propose a new feature or roadmap item
> - **[Send Compiled Feedback & Ideas](https://github.com/Lakis01/Brett/issues/new?template=feedback_and_ideas.yml)** — unstructured notes or bullet lists are completely fine
> - **[Share a Handcrafted Position Search Filter (JSON)](https://github.com/Lakis01/Brett/issues/new?template=position_filter.yml)** — export directly from **Board Pattern → Copy JSON / Export JSON…**
> - **[Report a Bug](https://github.com/Lakis01/Brett/issues/new?template=bug_report.yml)** — paste system info from **Help → About Brett → Copy system info**
> - **[Browse Open Feature Requests](https://github.com/Lakis01/Brett/issues?q=is%3Aissue+is%3Aopen+label%3Aenhancement)** · **[View All Open Issues](https://github.com/Lakis01/Brett/issues)**

---

## Planned & In Progress

### Active / High-Priority Areas

- **Mega-Scale Database Ingest (M2b) & Background Indexing**
  - True on-disk header table and external-sort position indexer for 1M–12M+ game archives (e.g. Mega Database) without multi-gigabyte RAM spikes.
  - Background player indexing starting immediately on database open (with save/reuse prompts for databases >500k games).
  - Incremental position-index updates and multi-database reference merging.
- **Position Search — Handcrafting Structural Filters (Community High Impact)**
  - Clean-room 64-square bitboard search is already fast across 10M+ games (`.brettstruct` sidecars + Rayon parallelism), with `AND` / `OR` / `NONE` / negated clauses and default-preset overrides.
  - Handcrafting accurate positional filters (like the existing **Stonewall**, **Maróczy Bind**, **Botvinnik**, **Hanging Pawns Classic**, and **Carlsbad** presets) takes genuine chess understanding — community JSON contributions are hugely valuable.
- **Game Review Heuristics**
  - Improve classical (non-neural-net) calls on *brilliant / great / strong / normal* moves beyond evaluation gradients and pin/sacrifice gates, reducing false positives on routine recaptures.
  - Natural-language tactical explanations and interactive post-game training questions.
- **Bayesian / Dirichlet Opponent Predictor Calibration**
  - Calibrate priors, decay half-life, and mixture parameters in **Preparation mode** (`src/players.rs`, `src/evaluation.rs`) against held-out Mega corpora (`≥90%` target calibration).
  - Exploratory research: federated/learned global predictor weighting parameters with offline backtesting.
- **Live Games & Broadcasts (Lichess & Chess.com)**
  - Continued stress-testing across multi-round broadcasts, classical move-40/60 time controls, live player statistics, Watchlist alerts, and Chess.com live feeds.
- **League Portal PGN Imports**
  - Harden automated parsing and roster discovery across regional and national federation sites; feedback with failing URLs or malformed PGNs is very welcome.
- **Repertoire Builder & Spaced-Repetition Study**
  - Real-world testing and edge-case feedback on repertoire import/build, transposition grouping, and SM-2+ / FSRS spaced-repetition drills.
- **UI, UX & Touchscreen Polish**
  - Continued clarity improvements across high-DPI Linux laptops and 2-in-1 touchscreens (finger drag-scrolling, left grip reordering, touch-sized controls, panel truncation stability).
- **Windows & macOS Testing & Parity**
  - Experimental prebuilt Windows (`.zip`) and macOS (`.dmg`) builds are published on [GitHub Releases](https://github.com/Lakis01/Brett/releases).
  - Track platform-specific dialog, directory, rendering, and crash reports in **[Windows Support (#8)](https://github.com/Lakis01/Brett/issues/8)** and **[macOS Support (#10)](https://github.com/Lakis01/Brett/issues/10)**.

### Medium-Term & Exploratory Ideas

- **Deep Player Clock-Usage Analytics (`[%clk]`)**
  - Standalone Clock Usage Analysis OS window is now shipped with Quick/Standard/Thorough passes, Move-1 discount, 2y temporal decay (`N_eff`), Endgame (41+) tracking, move arrows, clock-drop badges, and Typst/PDF export.
  - Future polish: time-trouble heatmaps by move number and deeper blunder/complexity cohort filtering.
- **Tree Trend Charts & "Find New Ideas" Scanner**
  - Multi-move quarterly area chart for opening popularity trends alongside the existing sparklines and live trend sources.
  - 1–6 ply downstream novelty / revival scanner.
- **Novelty Finder & Visual Pressure Heatmaps**
  - Automatic detection of first-played OTB moves against reference corpora (e.g. ICCF / Mega).
  - Board overlays for attacking rays, defended vs. undefended pieces, and square-control differentials.
- **2CBH Annotation Codec (`.2cba`)**
  - Decode and write native `.2cba` annotations directly inside the 2CBH container (currently preserved losslessly via `.brettann` sidecar on save).
- **Direct Scid `.spf` Portrait Loading & Permissive Portrait Outreach**
  - Read optional local `Players.spf` packs directly without manual pre-conversion, and explore permissively licensed portrait sources.
  - *Note:* No third-party player photo packs are ever committed or distributed with Brett until copyright and privacy clearance are verified (see [docs/PHOTOS.md](docs/PHOTOS.md)).

---

## Releases

| Version | Release date | New features | Notable improvements |
|---------|--------------|--------------|----------------------|
| **Unreleased (`main`)** | Upcoming | **Standalone Clock Usage Analysis window** (separate OS viewport, live ETA + cache-hit tracking, optional `analysis.db` save toggle, 2y/1y/all temporal decay with `N_eff`, Move-0 baseline with Move-1 discount, Move-41+ endgame tracking distinguishing sudden-death vs move-40 bonus, bigger board diagrams with move arrows, and main-board-style clock drop badges)<br>**Help → FAQ & Guide** (in-app 8-topic guide covering Lichess API token, ICCF DB, player-photo copyright policy, predictor math, Cloud Engine merging, `analysis.db` cache heuristics & design calls)<br>**Expandable `Settings` top menu** (quick access to all tabs, board themes, piece sets, review presets, touch mode & export/import)<br>**SCID3 writing** (legacy `.si3`/`.sn3`/`.sg3` triples via Save database as… → SCID3; validated against SCID's own `scidpgn`)<br>**CBV packing** (Save database as… → CBV packs a classic CBH set from any open database into a stored-block `.cbv` archive; Save-As only) | **Larger Lichess Broadcast tournament logos** & restructured multi-line broadcast sidebar (`84×50` list logos, `88×52` header logos, `80×48` news logos)<br>**Clearer move labels** (replaced ambiguous `m25` notation with plain numeric ticks / `Move 25`)<br>**`Help → About Brett`** updated to credit Markus Hinterreiter and the Brett contributors with repo/contributor links<br>**Batch Engine Sweep** header clarifies MultiPV-1 scope vs full Game Review<br>**MultiPV-3 caching** in `analysis.db` during Game Review & Clock Analysis<br>**Peak Elo date tracking** & expanded **Structure Plans** explanations |
| **0.3.5** | 2026-12-26 | **Clock Usage Analysis** (initial Quick/Standard/Thorough S-curve pacing, EWMA score, archetypes, 4-signal complexity & Typst/PDF export)<br>**Syzygy 7-piece tablebases** (live Lichess API probing, local `SyzygyPath` config, 4 one-click endgame test positions, Practice vs Tablebase)<br>**Negated & Override position filters** in Board Pattern editor + **`.zip` contribution bundle export**<br>**Chess News & Upcoming Tournaments** hub tab (RSS/Atom roundup + optional launch card)<br>**Graphical Material Counter** in board strips<br>**Puzzle Streak**, adaptive Lichess difficulty & Lichess-style puzzle settings (`Pause on wrong move`, auto-next, local CC0 CSV pack)<br>**Tracked Players live alerts** across Lichess Broadcasts, Lichess online games & Chess.com (Lichess preferred)<br>**Pending Database Changes** modal (per-game `●` dot, revert, commit now, optional leave-edited-game prompt)<br>**Prep Intel Battlegrounds** (best-first repertoire intersection & sparse-sample gating)<br>**FSRS spaced-repetition drills**<br>**Live Wall** overhaul (full-width toggle, last-move highlights, titles/flags/ratings/clocks, TV & Chess.com Wall)<br>**Batch Sweep** engine/analysis utility<br>**Print Studio** (5 Typst/PDF presets: Game, Game Review, Prep Dossier, Worksheet, Structure Handout)<br>**Live broadcast player statistics** (click player in live strip or standings for tournament rank, score, TPR, ΔElo, tiebreaks, round games, or Lichess user perfs/WDL)<br>**Position from image** enabled by default (auto-opens on drop) | Cross-platform Windows CI unit test fixes, headless Linux print test fix & Flatpak CI ordering<br>**Eval bar stability** (removed fake DB-aggregate `+1` jump before cloud eval arrives)<br>**Live Lichess `Date` header** fallback (`UTCDate` / `createdAt` / today UTC)<br>**Website `Site` tags** open directly in browser instead of OpenStreetMap<br>**Online real-name Wikipedia/FIDE lookup** (strips `handle (Real Name)` + ChessABC FIDE fallback)<br>**Clock pacing summary** (alias-aware newest-first scan, low-sample warning, scan-older option)<br>**Player Profile** compact games/score icons, **Add to My Players** toggle, **Track player** button, and auto-flip board to viewed player's color<br>**Hardware touchscreen detection** (`Auto` status pill + drag-scroll fix)<br>**Live Hub selection list auto-refresh** (hover-paused, flicker-free)<br>**Puzzles ↔ Live game switching** (auto-jumps to `Moves` and pauses active puzzles)<br>**Touchscreen list scrolling** (drag-to-scroll on row body, dedicated left reorder grip, wider non-floating scrollbars, hover-popover suppression while scrolling)<br>**Readable classical & multi-stage time controls** (`45' + 30"`, `90' + 30"`, `40/90' + 30' + 30"`, move-40/60 bonus tooltips)<br>**Live country flags fixed** (`WhiteFed`/`BlackFed` tags instead of redundant `PAR`/`BUL` team text)<br>Threaded non-blocking save file dialogs (PR #11)<br>Leagues & Portals / TWIC / Position Search responsive layout fixes<br>Duplicate enrichment merge backfilling headers, FIDE IDs, clocks, evals & extended mainlines<br>Future broadcast round start-time countdowns in local timezone |
| **0.3.4** | 2026-12-12 | Position filter JSON export/import & sharing workflow<br>92 animated strategic plans across 16 structure families with master-level explanations<br>GitHub issue forms for bugs, feedback & position filters<br>Automated Flatpak release packaging | Eval-bar stale-cache stabilization<br>Lossless `.brettann` annotation & review NAG persistence for 2CBH saves<br>Game Review start-from-ply selector & upgraded Great (`!`) / Brilliant (`!!`) detection<br>2CBH chained sibling variation ordering & native payload checksums (PR #2, PR #3)<br>Native `rfd` file dialogs replacing `zenity`/`kdialog` (PR #6)<br>Live broadcast off-live/concluded-game guards & in-window round/board switcher |
| **0.3.3** | 2026-12-05 | Smart `chessdb.cn` filtering & background game-review overhaul | League roster parsing fixes & version metadata updates |
| **0.3.2** | 2026-11-25 | Expanded league portal imports & multilingual name/alias handling | Position search & UI refinements |
| **0.3.1** | 2026-11-23 | Repertoire Builder & SM-2+ spaced-repetition trainer | UI polish & updated README screenshots |
| **0.3.0** | 2026-11-23 | Clean-room 64-square bitboard **Position Search** (51 structural presets + `.brettstruct` sidecars)<br>**Open Databases** shelf with multi-select, drag-to-copy/dedup & merge confirmation<br>Automatic TWIC downloader & tournament archive browser<br>Unified **My Games** database & startup online sync | Wikipedia/Wikidata historical federations (1800–present) & `P2962` title timelines<br>Batch player metadata enrichment & custom 400 px WebP portraits<br>Bidirectional SQLite `analysis.db` cache + dual Eval & Think-Time review chart<br>Per-player clock pacing summary in Player Profile |
| **0.2.0** | 2026-11-17 | Restored unified **Tree** workspace & folded **Game Review** into **Engine** | Lichess Cloud Eval reuse before local review pass<br>Historical federation vector flags & country-priority fixes |
| **0.1.7** | 2026-11-08 | `DESIGN.md` Operate-mode overhaul (carbon-slate workspace, warm wood/stone board, player strips)<br>Bundled 4:3 flag atlas (195 flags) & historical vector flags (`URS`, `YUG`, `GDR`, `TCH`, `SCG`, etc.)<br>Online incremental cache (`~/.cache/brett/online`)<br>9-category customizable `GameCategoryColors` | Horizontal stacked W/D/B bars & color-blind player W/D/L bars<br>Zero-commit hover-to-preview across all game lists (`←`/`→`/`Home`/`End`)<br>Resilient incremental Lichess PGN streaming<br>`.brettplayers` sidecar & Mega index `max_plies=40` cap |
| **0.1.6** | 2026-11-04 | Stockfish dev continuous Elo calibration<br>ECO / Opening auto-classification dialog | Deduplicated Lichess depth header in Cloud Engine |
| **0.1.5** | 2026-11-04 | External ICCF Correspondence Reference Base one-click download<br>Board arrows & coloured squares (`%csl`/`%cal`/`%draw`) | Open Recent (5) submenu & Typst print export refinements |
| **0.1.4** | 2026-11-04 | ChessBase 17 zero-indexed `.2cbh` name decoding | Fixed `?` player names in CB17 archives |
| **0.1.3** | 2026-11-03 | Mega Database compatibility & release packaging | Clean file picker filters & directory auto-detection |
| **0.1.2** | 2026-11-03 | Native ChessBase **2CBH** reader & writer | Container-first round-trip for moves, variations, Chess960 & metadata |
| **0.1.1** | 2026-11-03 | Wikipedia/Wikidata player summaries on demand | Local summary caching & attribution links |
| **0.1.0** | 2026-11-02 | **Database formats:** PGN streaming index, native SCID3/SCID4 reader & SCID4 writer, classic ChessBase CBH reader & writer<br>**Opening Tree:** Zobrist position index, Polyglot `.bin`, `.ctg`, `.abk`, `.bkt` books, Lichess Masters/All & `chessdb.cn`<br>**Opponent Preparation:** Player directory, empirical-Bayes `predict_v2`, Lichess/Chess.com/ChessABC imports<br>**Engine & Review:** Async UCI engine, Game Review with accuracy & eval chart, board eval bar, PGN `[%clk]` clocks<br>**MIT permissive core:** `cozy-chess` 0.3.4, native PGN parser, Typst print export, World Champion lineages | Castling by king drag, editable PGN tags, branch chooser popup, FIDE profile links, read-only source-database safety guards |

---

## Completed Milestones Summary

- [x] **M1 — Database index:** Header-only streaming PGN index, lazy per-game tree loading, byte-offset seeking.
- [x] **M2a — Position index & opening tree:** Zobrist keys, memory-mapped sorted store, W/D/L, Elo/date aggregates, clickable tree.
- [x] **Native SCID3/SCID4, classic CBH, and 2CBH support:** Read/write workflows with rollback-safe atomic replacement and `.brettann` annotation persistence for 2CBH.
- [x] **Native opening books & cloud references:** `.bin`, `.ctg`, `.abk`, `.bkt` books plus live Lichess Masters/All, ChessABC, `chessdb.cn`, and Lichess Cloud Eval.
- [x] **Opponent Preparation & Smart Predictor core:** Multi-source compilation, cross-source spine-hash deduplication, time-decayed empirical-Bayes Dirichlet model, OTB vs. online filtering, Consistency / Booked-up badges, and hover-to-preview browsing.
- [x] **Engine, Tablebases, Clock Analysis & Game Review:** Multi-slot UCI engine management (Stockfish, `lc0`, etc.), persistent SQLite `analysis.db` cache (MultiPV 1–3), 7-piece Syzygy probing (live API + local path), Practice vs Tablebase, book-aware Game Review, Batch Engine Sweep, and standalone Clock Usage Analysis window (S-curve pacing, Move-1 discount, temporal decay, Endgame 41+ stats, move arrows, clock drops, Typst/PDF export).
- [x] **Bitboard Position Search & Structure Plans:** Fast 64-square matcher, 51 presets, negated clauses, custom overrides, JSON filter export/import, and 92 animated strategic plans.
- [x] **Repertoire, Drills & Study:** Opening Repertoire Builder with transposition grouping, SM-2+ & FSRS spaced-repetition drills, and Lichess puzzles.
- [x] **Live Games, Broadcasts & Importers:** Live Lichess broadcasts & server TV/user streams, Chess.com live/streamers, Wall & Standings views, Watchlist alerts, readable multi-stage time controls, live player statistics, TWIC downloader, and league portal importers.
- [x] **Print Studio & Position Recognition:** Typst/PDF exporter with 5 presets and embedded SVG board diagrams; offline diagram/screenshot recognition (`chesstal`, default `image-import` feature).
- [x] **Permissive MIT dependency stack:** Replaced GPL crates (`shakmaty`, `pgn-reader`) with MIT-licensed `cozy-chess` 0.3.4 and Brett-owned parsers/hashes (see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [docs/GPL_OPTIONS.md](docs/GPL_OPTIONS.md)).

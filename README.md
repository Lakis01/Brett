# Brett

<p align="center">
  <img src="assets/brett.webp" alt="Brett logo" width="180">
</p>

<p align="center">
  <a href="https://github.com/Lakis01/Brett/releases"><img src="https://img.shields.io/github/v/release/Lakis01/Brett?style=flat-square&label=Release" alt="Latest Release"></a>
  <a href="https://github.com/Lakis01/Brett/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/Lakis01/Brett/release.yml?style=flat-square&label=Release%20Build" alt="Release Build Status"></a>
  <a href="https://github.com/Lakis01/Brett/releases"><img src="https://img.shields.io/github/downloads/Lakis01/Brett/total?style=flat-square&label=Downloads" alt="Total Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Lakis01/Brett?style=flat-square&label=Code%20License" alt="Code License (MIT)"></a>
  <a href="#iccf-database-notice"><img src="https://img.shields.io/badge/Optional%20ICCF%20DB-Non--Commercial-D97706?style=flat-square" alt="Optional ICCF DB: Non-Commercial"></a>
  <a href="#dependencies"><img src="https://img.shields.io/badge/Rust-1.97%2B%20(2024)-orange?style=flat-square&logo=rust" alt="Rust MSRV"></a>
  <a href="#platform-support"><img src="https://img.shields.io/badge/Platform-Linux%20%7C%20Win%20%2F%20macOS%20(exp)-blue?style=flat-square" alt="Supported Platforms"></a>
</p>

<p align="center">
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="#performance--benchmarks">Benchmarks</a> ·
  <a href="https://github.com/Lakis01/Brett/releases">Releases</a> ·
  <a href="#dependencies">Dependencies</a> ·
  <a href="https://github.com/Lakis01/Brett/issues/new?template=feature_request.yml">Suggest a Feature</a> ·
  <a href="https://github.com/Lakis01/Brett/issues/new?template=bug_report.yml">Report a Bug</a>
</p>

> **Releases & Dependencies at a Glance:** Prebuilt packages (Linux `.AppImage`, `.deb`, `.flatpak`, `.tar.gz`, experimental Windows `.zip`, and macOS `.dmg`) live on **[GitHub Releases](https://github.com/Lakis01/Brett/releases)**. Built on a pure-Rust, zero-GPL permissive stack (`eframe`/`egui`, `cozy-chess`, `rusqlite`, `memmap2`, `rayon`, `ureq`) with optional runtime integrations for Stockfish / `lc0`, Typst PDF export, and `libnotify` desktop alerts — see **[Dependencies](#dependencies)** for full build & runtime details.

Brett is a free, open-source pure-Rust chess preparation and database suite built for opening preparation, multi-source opponent scouting, database management, game review, and deep position analysis. It handles multi-million-game archives such as Mega Database 2026 (~12M games) with background indexing so the workspace stays responsive.

### Supported Formats & Sources

<p align="center">
  <strong>Databases:</strong>&nbsp;
  <a href="#databases"><img src="https://img.shields.io/badge/2CBH%20(.2cbh)-Read%20%26%20Write-2EA043?style=flat-square" alt="2CBH (.2cbh) Read & Write"></a>
  <a href="#databases"><img src="https://img.shields.io/badge/CBH%20(.cbh)-Read%20%26%20Write-2EA043?style=flat-square" alt="CBH (.cbh) Read & Write"></a>
  <a href="#databases"><img src="https://img.shields.io/badge/SCID4%20(.si4)-Read%20%26%20Write-2EA043?style=flat-square" alt="SCID4 (.si4) Read & Write"></a>
  <a href="#databases"><img src="https://img.shields.io/badge/PGN%20(.pgn)-Read%20%26%20Write-2EA043?style=flat-square" alt="PGN (.pgn) Read & Write"></a>
  <a href="#databases"><img src="https://img.shields.io/badge/SCID3%20(.si3)-Read%20%26%20Write-2EA043?style=flat-square" alt="SCID3 (.si3) Read & Write"></a>
  <a href="#databases"><img src="https://img.shields.io/badge/CBV%20(.cbv)-Pack%20%26%20Unpack-2EA043?style=flat-square" alt="CBV (.cbv) Pack & Unpack"></a>
</p>
<p align="center">
  <strong>Opening Books &amp; Print:</strong>&nbsp;
  <a href="#tree-workspace-and-position-index"><img src="https://img.shields.io/badge/Polyglot-.bin-5865F2?style=flat-square" alt="Polyglot .bin"></a>
  <a href="#tree-workspace-and-position-index"><img src="https://img.shields.io/badge/ChessBase-.ctg-5865F2?style=flat-square" alt="ChessBase .ctg"></a>
  <a href="#tree-workspace-and-position-index"><img src="https://img.shields.io/badge/Arena-.abk-5865F2?style=flat-square" alt="Arena .abk"></a>
  <a href="#tree-workspace-and-position-index"><img src="https://img.shields.io/badge/Shredder-.bkt-5865F2?style=flat-square" alt="Shredder .bkt"></a>
  <a href="#databases"><img src="https://img.shields.io/badge/Print%20Studio-Typst%20%2F%20PDF-8B5CF6?style=flat-square" alt="Print Studio Typst / PDF"></a>
</p>
<p align="center">
  <strong>Cloud &amp; Metadata:</strong>&nbsp;
  <a href="#tree-cloud-evaluation-and-online-accounts"><img src="https://img.shields.io/badge/Lichess-Explorer%20%26%20Cloud%20Eval-38434F?style=flat-square" alt="Lichess Explorer & Cloud Eval"></a>
  <a href="#online-imports"><img src="https://img.shields.io/badge/Chess.com-Imports%20%26%20Live-38434F?style=flat-square" alt="Chess.com Imports & Live"></a>
  <a href="#tree-workspace-and-position-index"><img src="https://img.shields.io/badge/ChessABC-OTB%20Tree%20%26%20Games-38434F?style=flat-square" alt="ChessABC OTB Tree & Games"></a>
  <a href="#tree-cloud-evaluation-and-online-accounts"><img src="https://img.shields.io/badge/chessdb.cn-Deep%20Cloud-38434F?style=flat-square" alt="chessdb.cn Deep Cloud"></a>
  <a href="#code-map"><img src="https://img.shields.io/badge/Syzygy-7--man%20TB-38434F?style=flat-square" alt="Syzygy 7-man TB"></a>
  <a href="#settings"><img src="https://img.shields.io/badge/Wikipedia%20%2F%20Wikidata-Bios%20%26%20Titles-38434F?style=flat-square" alt="Wikipedia / Wikidata Bios & Titles"></a>
</p>

### Recommended Setup (Optional, ~1 min)

- **ICCF Correspondence Reference Base** for opening preparation and engine verification (~88k high-level ICCF games, 2350+ Elo). Brett offers a one-click download on first launch, or grab it manually from [Lakis01/brett-correspondence_reference_base](https://github.com/Lakis01/brett-correspondence_reference_base) (includes both Git CLI and non-technical ZIP instructions and default folders; see also [ICCF database notice](#iccf-database-notice)).
- **Personal Lichess API Token (~1 min)** to unlock the full Lichess Opening Explorer (**Lichess** & **Both** tabs in **Tree**), faster account imports, and higher-limit cloud eval lookups (no scopes/permissions needed). Follow the **[1-Minute Lichess API Token Recipe](#lichess-api-token-setup)** below.

## Performance & Benchmarks

Measured on a Linux release build (Intel Core i7-1355U, 32 GiB RAM) across `Mega Database 2026.2cbh` (**12,057,231 games**, 11.3 GiB core set: 2.2 GiB `.2cbh`, 3.5 GiB `.2cbg`, 2.8 GiB `.2cba`, 2.0 GiB `.2lid`, 764 MiB `.2lgd`), `Correspondence_2350.si4` (**87,927 games**), and `My Games.2cbh` (**3,128 games**):

| Operation | Dataset | Result | Breakdown / Notes |
| --- | --- | ---: | --- |
| **Open & index 2CBH archive** | `Mega Database 2026.2cbh` (12,057,231 games) | **1.82 s** | 2.21 s end-to-end UI open (container 0.01 s, `.2lid` 0.00 s, 12.06M entry scan 1.80 s, `.2lgd` attach 0.00 s, install 0.02 s) |
| **Load Player Directory** | `Mega Database 2026` (484,775 players) | **2.05 s** | Cached `.brettplayers` sidecar hit |
| **Bitboard position + model-game search** | `Mega Database 2026` (12,057,231 games) | **~10 s** | Maróczy Bind (no K-side fianchetto) + `[Mod]` flag returning **~200** model games |
| **Open SCID4 database** | `Correspondence_2350.si4` (87,927 games) | **0.62 s** | Direct native `.si4`/`.sn4`/`.sg4` reader |
| **Open personal 2CBH & build players** | `My Games.2cbh` (3,128 games) | **0.41 s** | Warm open (0.68–0.76 s cold startup); 2,170-player directory built in **0.05 s** |
| **Lazy player-header reads** | `Mega Database 2026` (100,000 games) | **100.6 ms** | ~1.0 µs/game (`game_players`) |
| **Strided full game decode + structure match** | `Mega Database 2026` (10,000 games / 787,987 plies) | **1.29 s** | Warm (~7,800 games/s, 0 decode errors); 20.1 s cold random seeks |

## Roadmap & How You Can Help

See **[ROADMAP.md](ROADMAP.md)** for the full release history, completed milestones, and planned work.

Brett is actively developed and **welcomes non-technical players, testers, and contributors**:

- **[Suggest a Feature](https://github.com/Lakis01/Brett/issues/new?template=feature_request.yml)** — propose a new feature or roadmap item directly
- **[Send Compiled Feedback & Ideas](https://github.com/Lakis01/Brett/issues/new?template=feedback_and_ideas.yml)** — unstructured notes or bullet lists of bugs and ideas in one place are completely fine
- **[Share a Handcrafted Position Search Filter (JSON)](https://github.com/Lakis01/Brett/issues/new?template=position_filter.yml)** — craft patterns in **Board Pattern**, click **Copy JSON** / **Export JSON…**, and share with no coding or Git required
- **[Report a Bug](https://github.com/Lakis01/Brett/issues/new?template=bug_report.yml)** — include details or paste from **Help → About Brett → Copy system info**
- **Mathematics & Statistics:** Help calibrate the empirical-Bayes / Dirichlet opponent predictor in `src/players.rs` and `src/evaluation.rs`
- **Windows & macOS Testing:** Try the experimental prebuilt `.zip` and `.dmg` builds on [GitHub Releases](https://github.com/Lakis01/Brett/releases) and report findings in [Windows Support (#8)](https://github.com/Lakis01/Brett/issues/8) and [macOS Support (#10)](https://github.com/Lakis01/Brett/issues/10)

## Screenshots

### Opponent preparation & Smart predictor

![Opponent preparation workspace](assets/screenshots/opponent-preparation.webp)

The **Players** tab provides a direct preparation shortcut (White/Black squares right below the portrait) to launch scouting from any profile. Additional online accounts (**Lichess**, **Chess.com**, **ChessABC**) can be combined alongside local OTB databases and compiled into a single deduplicated player base cached on disk until its decay date by default—so restarting your device does not require recompiling the player base. In the right **Prep** tab, the **Off your public record** notice indicates that you have never reached this position over the board in public games (so an opponent cannot trace your public games to here), while the **Smart predictor** incorporates all available sources, recency trends, rating/speed priors, and Bayesian likelihoods to predict which move your opponent is most likely to play at the board.

### Player view, color-coded games & multi-provider Tree

![Player view and multi-provider Tree workspace](assets/screenshots/tree-workspace.webp)

The **Players** card shows biography metadata from Wikipedia/Wikidata, FIDE lookup, Rapid/Blitz/Peak ratings, lifetime score bars, and a game list **color-coded by game category** (Classical, Rapid, Blitz, Online). The **Tree** tab stacks every reference provider in one scrollable workspace: the local opening tree, the configured native `.bin`/`.ctg`/`.abk`/`.bkt` or live **ChessABC** opening book, and the **Lichess reference** explorer (**Masters**, **Lichess**, or **Both**) with clickable top games.

### Local & Cloud Engine Analysis, Correspondence Reference

![Engine tab, Cloud Engine, and Correspondence Reference](assets/screenshots/engine-review-workspace.webp)

The **Engine** tab combines **Game review** (reusing cached cloud evaluations up to target depth before invoking a local review engine), hot-swappable local UCI engine slots (`1`, `2`, `3`), the unified **Cloud Engine** table (`chessdb.cn` + Lichess Cloud Eval + local SQLite `analysis.db` cache), and the automatic local **Correspondence** reference database—shown alongside the filtered **My Games** tree on the left.

### Moves, PGN Fields & Annotations

![Moves, PGN tags, and Annotations workspace](assets/screenshots/moves-annotations-workspace.webp)

A complete game-analysis view featuring editable **PGN tags** (event, site, date, round, board, ECO, opening, ratings, crosstable jump), the interactive **Moves** score sheet with collapsible variations and inline board diagrams, and a compact **Annotations** card (hidden by default to maximize notation space; toggle with **Annotate** or `A`) providing color-coded move-quality symbols, evaluation NAGs, structural motifs, and automatic comment saving.

### Position Search, Strategic Plans & Metadata / Model Game Filters
![Position Search, Strategic Plans, and Model Game Filters](assets/screenshots/position-search-workspace.webp)
Brett's bitboard **Position Search** (`Plans & Structures`, `Endgames`, and the custom `Board Pattern` editor) can be combined with rich **metadata filters** (players, Elo, year, ECO, result, etc.) as well as ChessBase-style **Mega Flags / Model Game (`Mod`) filters** — shown here matching Maróczy Bind (no kingside fianchetto) Model games across all 12+ million games of Mega Database. Backed by `.brettstruct` indexing and Rayon parallelism, searches stay **very fast even across multi-million-game databases**, complete with animated strategic plans, custom preset sharing (`Export all…` / `Import…`), structure-side or opponent-side viewing, and Elo/date sorting.

## Licensing

| Component | License | Location |
| --- | --- | --- |
| **Brett source code** | [![MIT License](https://img.shields.io/badge/License-MIT-2EA043?style=flat-square)](LICENSE) | This repository ([`LICENSE`](LICENSE)) |
| **Piece artwork (`cburnett`)** | [![CC BY-SA 3.0](https://img.shields.io/badge/Artwork-CC%20BY--SA%203.0-4C9AFF?style=flat-square)](assets/pieces/README.md) | [`assets/pieces/`](assets/pieces/README.md) |
| **Fallback font (`DejaVu Sans`)** | [![DejaVu License](https://img.shields.io/badge/Font-Bitstream%20Vera%20%2F%20DejaVu-6C7380?style=flat-square)](assets/fonts/README.md) | [`assets/fonts/`](assets/fonts/README.md) |
| **Optional ICCF Reference DB** | [![Non-Commercial](https://img.shields.io/badge/ICCF%20DB-Non--Commercial%20%2F%20No--Resale-D97706?style=flat-square)](https://github.com/Lakis01/brett-correspondence_reference_base) | Separate repo ([`brett-correspondence_reference_base`](https://github.com/Lakis01/brett-correspondence_reference_base)) |

> [!NOTE]
> **Brett itself is fully MIT-licensed.** The optional ICCF Correspondence Reference Database is hosted in a separate repository, is **not bundled** in this repo, and is **not covered by the MIT License** — game data is provided courtesy of the ICCF under a strict **Non-Commercial / No-Resale License** (see [LICENSE-CRB.txt](https://github.com/Lakis01/brett-correspondence_reference_base/blob/main/LICENSE-CRB.txt) and [ICCF_NOTICE.md](ICCF_NOTICE.md)).

## Quick start (Linux)

Prebuilt packages (Linux `.AppImage`, `.deb`, `.flatpak`, `.tar.gz`, experimental Windows `.zip`, and macOS `.dmg`) are available on [GitHub Releases](https://github.com/Lakis01/Brett/releases). To build from source:

```sh
cargo run --release
```

Pass `--no-default-features` to omit the embedded `chesstal` diagram-recognition model (~4.5 MB).

The first launch opens an empty workspace with an **Open** prompt. Use
**File → Open database…** or drop a `.pgn`, `.si4`, `.si3`, `.cbh`, or `.2cbh`
onto the window. You can also pass a database path on the command line:
`cargo run --release -- /path/to/database.pgn`. Personal settings, caches, and
secrets live outside the repository; see [CONTRIBUTING.md](CONTRIBUTING.md) and
[Data safety](#data-safety).

## Dependencies

### Build prerequisites

- [Rust](https://www.rust-lang.org/tools/install) `1.97` or newer (`edition = "2024"`)
- A C compiler (for bundled SQLite and platform crates) and `pkg-config`

### Linux system packages

**Arch Linux / CachyOS**

```sh
sudo pacman -S --needed \
    rust pkgconf gcc fontconfig hicolor-icon-theme wayland libxkbcommon libx11
```

**Debian / Ubuntu**

```sh
sudo apt update
sudo apt install --no-install-recommends \
    build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
    libasound2-dev libfontconfig1-dev libssl-dev
```

**Fedora**

```sh
sudo dnf install \
    gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel libX11-devel \
    alsa-lib-devel fontconfig-devel openssl-devel
```

### Optional runtime dependencies

- **[Stockfish](https://stockfishchess.org/)** or any UCI chess engine (auto-detected via `$BRETT_ENGINE` or `/usr/bin/stockfish`)
- **[Leela Chess Zero (`lc0`)](https://lczero.org/)** — optional neural UCI engine (auto-detected with centipawn scaling)
- **[Typst CLI](https://typst.app/)** — compiles `.typ` exports from **Print Studio** directly into PDFs
- **`libnotify` (`notify-send`)** — optional desktop notifications on Linux for Live Watchlist alerts
- **XDG Desktop Portal** (GTK, GNOME, or KDE) — required for native file dialogs via [rfd](https://crates.io/crates/rfd)
- **[ICCF Correspondence Reference Base](https://github.com/Lakis01/brett-correspondence_reference_base)** — optional one-click download (~25 MB; non-commercial license)

### Core Rust dependencies (permissive licenses)

| Crate | Purpose | License |
| --- | --- | --- |
| [`eframe`](https://crates.io/crates/eframe) / [`egui`](https://crates.io/crates/egui) | Native immediate-mode desktop UI (Wayland & X11, glow) | MIT OR Apache-2.0 |
| [`cozy-chess`](https://crates.io/crates/cozy-chess) | Chess rules, legal move generation, SAN/FEN | MIT |
| [`cbvault-format`](https://crates.io/crates/cbvault-format) | ChessBase `.cbv` container reading (Brett packs stored blocks itself) | MIT |
| [`chesstal`](https://crates.io/crates/chesstal) *(optional, default on)* | Offline 2D diagram/screenshot position recognition (`image-import` feature) | MIT |
| [`rusqlite`](https://crates.io/crates/rusqlite) *(bundled)* | Persistent local SQLite `analysis.db` cache | MIT |
| [`memmap2`](https://crates.io/crates/memmap2) | Memory-mapped position indexes & optional photo packs | MIT OR Apache-2.0 |
| [`rayon`](https://crates.io/crates/rayon) | Data-parallel bitboard position search & indexing | MIT OR Apache-2.0 |
| [`ureq`](https://crates.io/crates/ureq) | HTTP client for Lichess, Chess.com, ChessABC, `chessdb.cn`, TWIC, Wikipedia | MIT OR Apache-2.0 |
| [`image`](https://crates.io/crates/image) | PNG, WebP, JPEG, and GIF decoding/encoding (pieces, flags, portraits) | MIT OR Apache-2.0 |
| [`rfd`](https://crates.io/crates/rfd) | Native OS file open/save dialogs | MIT |
| [`serde_json`](https://crates.io/crates/serde_json) | Settings, API payloads, and Position Search filter JSON export/import | MIT OR Apache-2.0 |
| [`flate2`](https://crates.io/crates/flate2) / [`tar`](https://crates.io/crates/tar) | Archive handling for ICCF downloads and TWIC zips | MIT OR Apache-2.0 |
| [`sha2`](https://crates.io/crates/sha2) | SHA-256 verification for reference database downloads | MIT OR Apache-2.0 |
| [`deunicode`](https://crates.io/crates/deunicode) | Transliteration for fuzzy player matching & deduplication | BSD-3-Clause |
| [`anyhow`](https://crates.io/crates/anyhow) / [`tracing`](https://crates.io/crates/tracing) | Error context & structured diagnostics | MIT OR Apache-2.0 |

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for full asset and format-reference notices.

## Platform support

Linux is the supported and tested platform. Brett has been built and visually
tested on **Arch Linux with KDE Plasma Wayland plus Xwayland**; the binary is
built with both the X11 and Wayland backends. Other mainstream Linux
distributions should work if the Rust/X11/Wayland build dependencies and
GTK, GNOME, or KDE XDG Desktop Portal backends (required by 
[rfd](https://crates.io/crates/rfd)) are installed, but they have not been 
validated here. Package names and desktop integration vary by distribution.

**Windows and macOS are experimental and not yet regularly tested.** Automated builds produce
Windows (`.zip`) and macOS (`.dmg`) release artifacts, but file dialogs (see 
[rfd](https://crates.io/crates/rfd)), XDG directory assumptions, and the windowing/rendering stack still need real-world validation and platform-specific polish on both OSes. **Windows and macOS testers are 
strongly encouraged** to try the [release builds](https://github.com/Lakis01/Brett/releases) 
and share findings in [Windows Support (#8)](https://github.com/Lakis01/Brett/issues/8), [macOS Support (#10)](https://github.com/Lakis01/Brett/issues/10), or a new [bug report](https://github.com/Lakis01/Brett/issues/new?template=bug_report.yml).

> **Note on Wayland drag-and-drop:** The current windowing backend (`winit 0.30`) does not yet support OS file drag-and-drop from file managers (such as Dolphin or Nautilus) onto native Wayland windows. Use **File → Open database…** and **Board → Set up position… → From image…**, or launch under XWayland (`WAYLAND_DISPLAY="" cargo run --release`) if you need drag-and-drop on Wayland.

## ICCF database notice

Brett can download and use an optional, curated
[ICCF Correspondence Reference Base](https://github.com/Lakis01/brett-correspondence_reference_base)
(~10 MB; games from 2021–present with both players rated 2350+), displayed as a
dedicated reference in the Engine tab beside Lichess Cloud Eval and chessdb.cn.
Because serious correspondence players back their choices with multi-day deep
engine analysis, moves heavily favoured there serve as a high-trust practical
indicator. The snapshot is refreshed sporadically — you may star that
repository to be reminded of updates.

On first launch, Brett offers a one-click download (~25 MB archive including the precompiled `.brettpos` index) that unpacks directly to `~/.local/share/brett/databases/iccf/`. For manual installation (both **Git CLI** and **non-technical ZIP download** instructions), see the [brett-correspondence_reference_base README](https://github.com/Lakis01/brett-correspondence_reference_base). Brett auto-detects `Correspondence_2350.si4` at any of these default locations:

- `~/.local/share/brett/databases/iccf/Correspondence_2350.si4` (or `$XDG_DATA_HOME/brett/databases/iccf/`)
- `databases/iccf/Correspondence_2350.si4` inside the Brett source checkout or next to the `brett` / `brett.exe` binary
- `~/Downloads/Brett Resources/Correspondence Database/Correspondence_2350.si4`
- Any path set in `BRETT_CORRESPONDENCE` (overrides the defaults)

Permission was granted under ICCF's terms
for personal use only:

> **The ICCF database is provided for personal use only and may not be sold or
> re-sold to any third party.**

This notice applies to the ICCF database, the copy in `databases/iccf/`, and
any derived copy. It does not alter the MIT licence of Brett's source code.
Obtain newer snapshots from ICCF or the companion repository above under ICCF's
terms. See [ICCF_NOTICE.md](ICCF_NOTICE.md).

## Lichess API token setup

Creating a personal Lichess API token takes about a minute and unlocks the full **Lichess** & **Both** opening explorers in the **Tree** tab, faster account imports, and higher-limit cloud evaluation lookups. **No special permissions/scopes are required.**

1. Sign in to <https://lichess.org>.
2. Open <https://lichess.org/account/oauth/token/create> (also linked inside Brett under **Settings → Review & API → Lichess API**).
3. Enter a short description (e.g. `Brett`).
4. Leave **all permission scopes unchecked / off**.
5. Click **Create** / **Submit** and copy the `lip_...` token immediately — Lichess shows it only once.
6. Connect it to Brett using either option:
   - **Settings UI (easiest):** Open **Settings** in the top menu bar → **Review & API** → under **Lichess API**, paste the `lip_...` token and click **Save** (stored locally in `$XDG_CONFIG_HOME/brett/references.json`, i.e. `~/.config/brett/references.json`).
   - **Environment variable (keeps the token out of config files):** Export `BRETT_LICHESS_TOKEN="lip_..."` before launching Brett. This overrides any saved token.

## What works

### Databases

- **PGN** files with a streaming header index: opening a 50,000-game file records
  headers and byte ranges, then builds a full tree only for the selected game.
- **SCID4 and SCID3** databases through an independent native reader
  (`src/scid.rs`). Brett reads the `.si4`/`.sn4`/`.sg4` triple directly; no SCID
  installation, conversion step, or SCID code is involved. Legacy SCID3
  (`.si3`/`.sn3`/`.sg3`) uses the same reader.
- **SCID4 and SCID3 export** through a native writer (`src/scid/writer.rs`).
  **File → Save database as… → SCID4** writes a new `.si4`/`.sn4`/`.sg4` triple
  with headers, comments, clocks, NAGs, variations, and custom starts;
  **Save database as… → SCID3** writes the legacy `.si3`/`.sn3`/`.sg3` layout
  (128-byte index header, 46-byte entries). Existing triples are backed up and
  restored if the replacement fails; source databases are never overwritten.
- **Typst print export** for the current game. **File → Export current game as
  Typst…** writes A4, two-column source with a bold mainline, indented
  variations and comments, and real SVG board diagrams at user-chosen plies.
  Typst can compile a PDF locally when requested. See
  [docs/PRINT.md](docs/PRINT.md).
- **ChessBase 2CBH** databases through a native reader and writer
  (`src/twocbh/`). This is the current ChessBase container. Brett reads and
  writes moves, variations, headers, names, standard chess, Chess960, and
  nested variations. `.2cba` annotation items are not decoded yet, so
  comments, NAGs, clocks, and evaluations are not written.
- **Classic ChessBase CBH** databases through a native reader and writer
  (`src/cbh/`). Brett opens the `.cbh` header file and its `.cbg` moves,
  `.cba` annotations, and `.cbp`/`.cbt`/`.cbc`/`.cbs` names directly. This is
  the older multi-file format, not CBH2/2CBH. **File → Save database as… →
  Classic CBH** writes a fresh companion set.
- **ChessBase CBV archives** (`src/cbv.rs`): Brett unpacks `.cbv` containers
  into a classic CBH library, and packs them again — **File → Save database
  as… → CBV** writes the classic companion set into a single `.cbv` archive
  from any open database (PGN, SCID3/4, CBH, 2CBH), using stored (uncompressed)
  blocks in v1, so archives are larger than ChessBase-compressed ones. CBV
  saving is Save-As only and never rewrites the opened archive in place.
- Lazy game loading for all three formats, a searchable game list, and a
  **Players** tab with career W/D/L, score, Elo, year range, and per-player
  game lists.
- Full game-tree import for all formats: recursive variations, comments, NAGs,
  `SetUp`/`FEN` positions, and analysis null moves.
- Drag and drop a `.pgn`, `.si4`, `.si3`, or `.cbh` onto the window, or use
  **File → Open database…**.
- Large archives such as the 11.1-million-game Mega Database are handled with
  interned headers, lazy session rows, and an O(1) row lookup. Above 500,000
  games the player directory is built in the background, so the game list stays
  usable while it runs. A full position index is built automatically only up to
  250,000 games; larger databases show a manual action, and full indexing is
  refused above 1,000,000 games until the external-sort indexer lands. Tree
  and opening-tree indexes have the same guard, and very large source files are
  rejected before they are opened just to be rejected.

### Tree workspace and position index

- A stable Zobrist key is computed for every mainline position. `(position,
  move)` statistics are aggregated into a sorted, memory-mapped file with
  games, W/D/L, Elo, and date ranges.
- The **Tree** tab stacks the local opening tree, the configured opening book, and the
  live Lichess explorer with top games in one workspace. The index is built in the
  background on first open and cached under `$XDG_CACHE_HOME/brett/index/`.
- A separate **opening-tree file** can be indexed for the Tree tab. Choose a
  PGN, SCID, or classic CBH database with **Choose…** or set its default in
  **Settings → Databases & sources**; the path is saved in `display.json` and
  loaded on the next launch. **Current DB** switches back to the open database.
  **Reference DB** switches the tree to the configured preparation reference.
- A source selector keeps one human-reference view in focus: the local database
  tree, Lichess Masters/All (with top games), live ChessABC, or a native opening
  book. Lichess games open as read-only previews. **Scout online…** opens the
  account-game panel for Lichess, Chess.com, or ChessABC.
- Native opening books: Polyglot `.bin`, ChessBase `.ctg` (with `.cto`/`.ctb`),
  Arena `.abk`, and Shredder `.bkt`. The Tree tab exposes each format through
  the same opening-book path and shows games, weight, score, W/D/B, and
  format-specific annotations.
- The index is built through a shared cache and edge format, with a streaming
  fast path for PGN and the generic library loader for SCID and classic CBH.
  See [docs/POSITION_INDEX.md](docs/POSITION_INDEX.md).

### Preparation

- Select a player on the **Players** tab (or start from **File → Prepare…**
  without a database open) and compile a deduplicated player book across local
  databases, ChessABC, and multiple Lichess / Chess.com accounts.
- Includes **Exclude online games** to strip Titled Tuesday and online
  fast-time-control experiments that would otherwise pollute an OTB repertoire,
  plus a reverse-colour warning when preparing a line your opponent frequently
  plays from the other side.
- For each opponent turn, **Smart Predictor** combines a background prior
  (ideally Mega Database, Lichess Masters, or another representative reference
  base) with the opponent's compiled games using a time-decayed Bayesian
  model weighting recency, time control, and OTB vs. online origin (parameters
  are under active calibration). It displays predicted move probabilities with
  visual likely-range bars, sample vs. recent game counts, emerging-trend
  sparklines, opponent vs. reference horizontal W/D/B bars, and merged engine
  evaluations (`chessdb.cn` + Lichess Cloud Eval + local cache). Experimental
  repertoire-style indicators (such as Booked-up / Freestyler and Kantian /
  Explorer) are also included in prototype form and under continued refinement.
- Probability mass is reserved for legal moves that do not appear in the data,
  so a move seen in 2/2 games is not shown as certain. The panel also shows a
  sample-size confidence label.
- At your turn the panel switches to the prepared player's moves so far in the
  current line, with each move's date, database score, and the likelihood and
  interval it had before it was played.
- The normal opening tree remains available in the separate **Tree** tab
  while the opponent-specific repertoire stays in **Preparation**.
- **Recent games** lists the newest games in the player book that reached the
  current position. The limit is configurable (default 10) and the list box
  height is vertically resizable. Clicking a game opens a read-only view;
  closing it returns to the same preparation position.
- The model is a time-decayed Dirichlet estimate with a background prior, a
  recent-window mixture, and an explicit residual for unobserved legal moves.
  Defaults: 18-month half-life, 24-month recent window, a sample-size-scaled
  background prior, and a 2-pseudo-game recent mixture.
- A separate reference PGN, SCID, classic CBH, or 2CBH database can supply the
  background prior.
  Brett indexes only the chosen rating window (default ±200 Elo, with a
  configurable rating offset) and caches it separately from the player index.
  If no reference is saved yet, `BRETT_REFERENCE` can supply a path. Without a
  usable reference, the panel visibly falls back to the current database prior
  and warns that it may be skewed.
- Player books are built from the player's mainline games in a background
  thread. Player identities ignore punctuation and word order, so
  “Fischer, Robert James” and “Robert James Fischer” share a book.
- **Settings → My player names** stores your aliases, highest priority first.
  The first alias is labelled **You** in the Players tab and replaces the
  literal `You` in preparation tag fields (the board strip still uses the
  alias). When a game contains one of the aliases, opening it flips the board
  to that side; the first matching name in list order wins, and the previous
  orientation is kept when nothing matches. Recent-game previews and **Exit
  prep** restore the side you were on before.
- Leaving preparation restores the game that was open before it started.
- See [docs/PREPARATION.md](docs/PREPARATION.md).

### Online imports

- **File → Import from Lichess…**, **Import from Chess.com…**, or **Import
  from ChessABC…** opens the single import dialog. It downloads public games
  for a username using public APIs. **Tree → Scout online…** is for
  browsing an opponent's recent games, not importing them.
- Lichess exports up to the requested number of games in one request.
  Chess.com has no bulk PGN endpoint, so Brett combines up to 36 recent monthly
  archives. ChessABC searches by player name or FIDE id.
- Imports are capped at 5,000 games and cached under
  `<cache-dir>/brett/online/`. Nothing is written next to a source database.

### Tree, cloud evaluation, and online accounts

- The **Cloud Engine** in the Engine tab combines chessdb.cn and the Lichess
  cloud evaluation. Its columns are **chessdb eval**, **Lichess eval (depth)**,
  and **line**; the move is part of the line, so there is no separate Move
  column. Every move in a Lichess line is hover-previewable and clickable.
- Rows are sorted by the average of the available chessdb/Lichess scores, best
  first for the side to move: White descending, Black ascending. Rows without
  an evaluation stay last. The best eight rows are always visible; the rest
  are under **More moves (N)**. Trailing chessdb-only rows are collapsed by
  default behind an expand control; Lichess and local-cache lines always stay
  visible. Chessdb-only rows say once that they have no Lichess evaluation and
  truncate after one ply.
- Colour is the delta to the best move for the side to move, not absolute White
  advantage: best green, worst red, missing evaluation grey, and mates dominate
  centipawns. chessdb.cn scores are normalised to White's point of view.
  Castling is matched across UCI encodings, and SAN uses `O-O`/`O-O-O`.
- **Tree** is for human practice: choose the current/configured database,
  Lichess Masters/All, ChessABC, or an opening book; compare move statistics,
  trends, and available games. Set the persistent reference base and tree/book
  defaults in **Settings → Databases & sources**. **Scout online…** browses
  player games; importing remains **File → Import**.
- **Preparation** is an independent opponent repertoire workspace, so starting
  a preparation no longer replaces the normal Tree view; its tab is only shown
  while the session is active.
- A configured local correspondence SCID database is used automatically in the
  **Engine** tab. Its inclusion and path are set in **Settings → Review & API →
  Correspondence database**. The bundled snapshot is
  `databases/iccf/Correspondence_2350.si4` in a source checkout; a copy at
  `~/Downloads/Brett Resources/Correspondence Database/Correspondence_2350.si4`
  is also found, and `BRETT_CORRESPONDENCE` overrides both. When no reference
  is detected at startup, Brett offers a one-click download; **Not now** keeps
  asking on later launches, while **Don't remind me again** plus **Not now**
  stops the prompt. The first open builds a cached position index in the
  background, and later opens reuse the memory-mapped cache. Bundled games are
  capped at 70 plies. See
  [docs/CORRESPONDENCE_DATABASE.md](docs/CORRESPONDENCE_DATABASE.md).
- Requests run off the UI thread, are debounced while navigating, and are
  cached in memory per FEN. Hovering a candidate move overlays the resulting
  position without changing the selected game node; removing the pointer
  restores the original position.
- chessdb.cn and the Lichess cloud evaluation are public. Lichess
  opening-explorer requests in practice need a personal OAuth bearer token (no
  scopes are required); if Lichess rejects the request, Brett points you to
  **Settings → Review & API → Lichess API**. See
  [Lichess API token setup](#lichess-api-token-setup) for the 1-minute steps.

### Engine analysis

- The **Engine** tab works with any UCI engine: type its executable path or use
  **Browse…** to pick a downloaded engine. **Default Stockfish** resets the path
  to `$BRETT_ENGINE` or `/usr/bin/stockfish`.
- Choose the engine's **Threads** and **Hash / RAM** size (up to 32,768 MB),
  then press **Apply & restart**. The settings are sent as UCI `setoption`
  commands when the engine advertises those options, saved in
  `<config>/brett/engine.json`, and reused at the next launch. Display and
  preparation/reference settings are stored in `display.json` and
  `preparation.json` beside it.
- Choose depth or time, 1–5 MultiPV lines, and auto-analysis on position change.
  The **Auto analyze** checkbox is saved in `display.json` and restored at the
  next launch, so it keeps the last state until you change it.
  Hovering a PV move previews its position; clicking a move plays the line up
  to that point. Results from an older position are discarded. PVs are shown
  with real move numbers (`25... e5 26. Nf3 Nc6`) and labelled **Engine PV**,
  **Lichess PV**, or **Lichess line** so analysis-line numbering never looks
  like a chess move number.
- The **Show** selector switches the Engine tab between **Local**, **Cloud**,
  and **Both**. **Both** keeps local UCI analysis and the **Cloud Engine**
  table visible together. **Cloud** is a true Cloud-only mode: the local
  engine is stopped and local engine/hardware settings and local analysis are
  hidden, not merely replaced by an eval. **Enable local engine** returns to
  Both.
- Local engine runs and Deep Cloud evaluations are cached automatically in a
  compact local SQLite database (`analysis.db`, typically staying within a few
  megabytes even across heavy daily prep). Lichess Cloud Eval itself is
  read-only from Lichess's API side—compute contributions go through Fishnet to
  prevent unverified or injected evaluations—so Brett keeps your personal
  analysis history locally and lets you export/import cache snapshots across
  machines.
- The worker performs the UCI handshake off the UI thread, waits for `readyok`,
  kills the engine cleanly on exit, and reports protocol or process errors in
  the panel.

### Game review

- **Game review** sits at the top of the **Engine** tab and starts a dedicated
  local process using the selected engine, thread count, and hash size, by depth
  or time per move, with a progress bar and cancel button. It remains available
  when local auto-analysis is off and also works while Engine is in Cloud-only
  mode. Review checks Lichess Cloud Eval first up to the configured depth (or a
  sensible breakoff depth in time mode) and finishes any remaining positions
  locally.
- Each move is graded from the centipawn change between the engine evaluation
  before and after the move: best move, excellent (≤20 cp lost), good
  (≤50), inaccuracy (≤100), mistake (≤250), or blunder (>250). Forced moves
  are marked without a centipawn penalty, and mate scores are compressed so
  they dominate normal evaluations without breaking the graph.
- The panel shows an estimated accuracy percentage, a white-perspective
  evaluation graph, and a clickable move list. Clicking a row jumps to that
  move. **Write NAGs to mainline** copies the grades into the in-memory tree as
  `!!`/`!`/`?!`/`?`/`??` annotations.
- Accuracy is a documented heuristic based on centipawn loss, not an official
  rating.

### Board and move list

- 2D board with the cburnett piece set, coordinates, legal-move hints, click or
  drag-and-drop to play moves, and branching into variations. Castling accepts
  a king dragged to its destination square (`g1`/`c1`/`g8`/`c8`) as well as to
  the rook.
- Player names, optional title badges (`WhiteTitle`/`BlackTitle`), and ratings
  are shown above and below the board on their playing side. Wikipedia/Wikidata
  title history can replace a tag with the title actually held on the game's
  date when an award year is known. When an optional
  local Scid photo pack is available, a portrait appears beside each player;
  **Settings → Show player photos** hides or shows it, and **Settings → Photo
  size** selects Small (38 px), Medium (54 px), or Large (72 px). Clicking an
  existing portrait opens a standalone 240×300 view; clicking an empty
  silhouette opens an image picker and stores the chosen image as a 400 px
  lossless WebP under `$XDG_CONFIG_HOME/brett/portraits/`, overriding the photo
  pack for that player. The profile's **Change…** and **Remove** actions replace
  or clear a custom portrait. The Players tab shows a fixed 34 px thumbnail in the
  list and the selected size in the player header. No photo data is
  redistributed with Brett — see [docs/PHOTOS.md](docs/PHOTOS.md).
  Federation flags appear on the board strips, Players list, and profile
  (hover for the country and available federation years); game lists omit
  player-nationality flags and show only a conclusive venue flag.
  **Settings → Player ratings** chooses the Elo/DWZ/USCF priority and can show
  every available rating instead of only the preferred one.
- Recognized world champions carry a gold crown (👑) in the board strips, the
  Players list, and the selected-player header. Hovering the crown explains the
  title line, reign, and one factual note (for example, Magnus Carlsen was
  World Champion 2013–2023). **Settings → Champion lineage** selects
  **FIDE/inclusive** (default; includes the four FIDE knockout champions from
  1999–2006) or **Classical/PCA** (the uninterrupted line from Steinitz). See
  [docs/CHAMPIONS.md](docs/CHAMPIONS.md).
- Start, Previous, Next, and End buttons sit beside the board and are hidden by
  default; **Settings → Show navigation buttons** reveals them. The keyboard
  shortcuts work either way.
- **Board → Set up position…** can read a board from a picture: **From image…**
  (or an image dropped onto the Brett window, which opens the setup dialog
  automatically) recognizes a 2D diagram or screenshot offline and fills the
  editor. **Black is at the bottom** turns the position when the picture shows
  Black's side. An image does not show the side to move, castling rights, or en
  passant, so check those before starting the game. Photos of a physical board
  are not supported. Included by default (pass `--no-default-features` to omit
  the embedded model when building from source).
- The FEN field lives in the bottom bar beside the move counter; clicking it
  copies the FEN. The move counter counts full moves, not plies.
- The Moves header keeps one metadata line: compact `R`/`B` chips, the event
  truncated rather than wrapped or squeezed, and the result right-aligned.
  ECO and Opening are always available as one compact editable row. The `🎯`
  button classifies only the current game from its mainline. If the game
  already has ECO/Opening values, Brett shows the current and proposed values
  and asks before replacing them; untagged games are filled without a prompt.
- Coloured squares and arrows are first-class board drawings: right-click or
  Shift-click to mark a square, drag with those buttons to draw an arrow, and
  click without a modifier to clear the current position's shapes. Ctrl/Shift
  selects red, Alt/Command blue, and one key from each group yellow, matching
  Lichess. Drawings round-trip through PGN `%csl`/`%cal`, SCID `%draw` input,
  and classic CBH `.cba` annotations.
- The right-side PGN panel has a styled game header, an editable tag table,
  result badge, unified `21px` move/NAG tokens, inline variation delimiters, and
  single-line clickable comment chips. **Settings → Show PGN tags** hides the whole
  editable tag card when you want more room for the move list, while **Show annotations**
  is hidden by default and toggles via **Annotate** (or `A`). WhiteElo and
  BlackElo are separate editable fields to the right of the White/Black name
  boxes; Elo is not appended to the name and there is no derived rating chip.
  Fields that are absent or empty are hidden by default; **Show empty** reveals
  the usual metadata fields so a new game can be filled in without adding each
  tag by hand. Board is hidden when empty unless **Show empty** is on or it was
  added with **+ Add tag → Board**, and it is written as `round.board` inside
  the Round tag. The Date field can be typed directly or opened as a calendar
  anchored to the field.
- **More tags (N)** / **Fewer tags** replaces the old arrow expanders. The
  additional-tag list is capped in height and scrolls, so a game with many
  tags does not push the move list off the panel. Tag names are fixed; values
  can be edited, tags can be removed, and common missing tags can be added.
- The whole Moves tab scrolls vertically, while the move list keeps its own
  bounded scroll area. Long annotations, comments, and tag cards therefore stay
  reachable instead of running past the bottom of the window.
- PGN clock comments (`[%clk ...]`) are parsed separately from human comments
  and shown by default. **Settings → Display → Show PGN clocks in the board
  strips** controls the remaining time at the right of each board strip.
- Hovering a move in the open game's move list previews the resulting
  position. This is controlled by **Settings → Preview moves on hover** and is
  off by default; tree, engine, and read-only preview hovers are always
  available.
- Chess figurines are used for piece moves. The embedded DejaVu Sans fallback
  provides the chess and annotation glyphs.
- Clicking an annotation opens the inline annotation editor. Right-clicking a
  move or annotation opens the grouped NAG palette, including `!?`, `+=`, `=+`,
  `∞`, `□`, and the other standard symbols. Comments are editable in the same
  panel.
- Keyboard: `←`/`→` previous/next move, `↑`/`↓` previous/next game,
  `Home`/`End` or `PageUp`/`PageDown` start/end, `F` flip board, `T` or `C`
  Tree, `Shift+P` Preparation, `M` Moves, `E` Engine, `R` Game review in Engine, `P` Players,
  `A` annotate the selected move, `O` online opponent panel, `D` date calendar,
  `Escape` closes the calendar, annotation
  editor, or board selection.
- At a position with more than one continuation, `→` opens a branch popup
  instead of silently following the mainline. The mainline is selected first
  and variations follow by most recent use in this session. Use `↑`/`↓` to
  choose, `Enter` or `→` to play, `1`–`9` to pick directly, and `Esc`/`←` to
  cancel. The popup also appears inside variations.

### Settings

- **Player ratings** — choose Elo, DWZ, or USCF as the priority and optionally
  show all available ratings.
- **My player names & unified My Games identities** — one alias per line,
  highest priority first. The first alias is labelled **You** in the Players
  tab, replaces the literal `You` in preparation tag fields, and automatically
  merges linked Lichess, Chess.com, and ChessABC online usernames under that
  single **You** player profile (sharing your custom portrait across all
  aliases). Matching games automatically orient the board to your side on open
  and during hover preview.
- **Display** — **Show player photos** (enabled when a local pack is present),
  **Photo size** (Small/Medium/Large), **Champion lineage** (FIDE/inclusive by
  default, or Classical/PCA), **Show navigation buttons** (off by default),
  **Show PGN tags** (on by default), **Show annotations** (off by default; toggle
  anytime via **Annotate** or `A`), **Game category colors** (Classical, Rapid,
  Blitz, Online), and **Preview moves on hover** (off by default). Custom player
  portraits live in `<config>/brett/portraits/` and custom position
  presets live in `<config>/brett/custom_structures.json`, so both
  persist across builds and updates. Photo data is not redistributed with Brett;
  see [docs/PHOTOS.md](docs/PHOTOS.md) and
  [docs/CHAMPIONS.md](docs/CHAMPIONS.md).
- **Player profiles & historical federations** — load Wikipedia/Wikidata summaries
  on demand, or click **Enrich…** in the **Players** tab (or **Settings → Enrich
  player metadata…**) to batch-enrich top players, 10+/3+ game players, or an
  entire database with progress and cancellation. Enrichment handles
  generational suffixes (`Jr`/`Sr`), historical spelling variants (`William` /
  `Wilhelm`), and multi-flag historical federations from 1800 to the present
  (`AUE`, `AUH`, `BOH`, `DEI`, `PRU`, `RUE`, `TCH`, `URS`, `YUG`, `GDR`, `FRG`,
  `SCG`, etc.) alongside Wikidata `P2962` title timelines.
- **Correspondence database** (**Settings → Review & API → Correspondence
  database**) — include or exclude the local correspondence database in the
  Engine tab, choose its file, or restore the conventional location. The
  database appears as a dedicated human-game reference section in Engine,
  separate from engine evaluations.
- **Databases & sources** — choose the persistent preparation reference base,
  opening-tree database, and optional native opening book. A blank tree source
  uses the current database; a disabled/blank preparation reference uses the
  current database as its visible fallback.
- **Lichess API** (**Settings → Review & API → Lichess API**) — create-token
  link, token field, and the `BRETT_LICHESS_TOKEN` override. The token is
  stored in `references.json` only if you save it here. See
  [Lichess API token setup](#lichess-api-token-setup).

## Development

For SCID databases, `cargo run --example scid_report -- file.si4` decodes
every game and reports failures; use it after format changes.

New contributors should read [CONTRIBUTING.md](CONTRIBUTING.md) first. It
covers the Linux prerequisites, build/test commands, secret hygiene, read-only
source rules, and the platform-support caveat.

```sh
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
cargo fmt --all

cargo run --release -- path/to/file.pgn
cargo run --release -- path/to/database.si4

cargo run --example report -- file.pgn           # PGN import statistics
cargo run --example index_report -- file.pgn     # header index + lazy-load timing
cargo run --example position_report -- file.pgn  # opening-tree index benchmark
cargo run --example predictor_eval -- file.pgn "Player Name" 20
                                                # chronological held-out metrics
cargo run --example scid_report -- file.si4      # decode every SCID game
scripts/scid-to-pgn.sh "/path/to/db" /tmp/opencode/out.pgn
```

`scripts/scid-to-pgn.sh` copies the SCID triple to `/tmp/opencode` first; it
never writes to the source database.

## Code map

| Path | Purpose |
| --- | --- |
| `src/library.rs` | `GameLibrary` interface, streaming PGN index, shared source metadata |
| `src/scid.rs` | Native SCID3/SCID4 reader and `ScidLibrary` |
| `src/scid/writer.rs` | Native SCID4 writer, namebase/index construction, rollback-safe export |
| `src/cbh/` | Native classic ChessBase CBH reader and writer |
| `src/twocbh/` | Native ChessBase 2CBH reader, `.2lgd` accelerator, and writer |
| `src/position.rs` | Position index, opening-tree statistics, shared library builder |
| `src/players.rs` | Player directory, alias grouping, per-player books, Bayesian prediction |
| `src/evaluation.rs` | Held-out log loss, Brier score, top-k accuracy, calibration |
| `src/online.rs` | Public Lichess, Chess.com, and ChessABC imports |
| `src/my_games.rs` | Unified My Games configuration, categorized sub-shelves, online startup sync |
| `src/account_finder.rs` | Repertoire-fingerprint matching to locate online accounts in clubs/teams |
| `src/twic.rs` & `src/league_import.rs` | Automated TWIC & regional league/broadcast tournament importers |
| `src/cloud.rs` | chessdb.cn, Lichess opening explorer, and Lichess cloud eval |
| `src/live.rs` | Live game broadcast & online follower streams |
| `src/domain.rs` | Game tree, PGN parsing, move lines, figurines, NAG palette, clocks |
| `src/engine.rs` | Asynchronous UCI process, multi-slot orchestration, parser, worker threads |
| `src/analysis_cache.rs` | Persistent SQLite `analysis.db` cache across engine families |
| `src/book.rs` & `src/book/` | Native Polyglot (`.bin`), ChessBase (`.ctg`), Arena (`.abk`), Shredder (`.bkt`) readers |
| `src/cbv.rs` | ChessBase `.cbv` container extraction into a classic CBH library, and stored-block packing of classic CBH sets |
| `src/search.rs` & `src/structure_plans.rs` | Clean-room 64-square bitboard position search, 51 middlegame structure presets, custom overrides with JSON export/import, and 92 animated strategic plans across 16 structure families |
| `src/repertoire.rs` & `src/srs_drills.rs` | Opening Repertoire Builder, SM-2+ & FSRS spaced-repetition drills |
| `src/puzzles.rs` | Interactive Lichess puzzles workspace |
| `src/prep_intel.rs` | Repertoire intersection ("Battlegrounds") & pre-round prep intelligence |
| `src/tablebase.rs` | Live 7-piece Lichess Syzygy API probing, Practice vs Tablebase & local `SyzygyPath` |
| `src/batch_sweep.rs` | Multi-game batch engine analysis sweep |
| `src/crosstable.rs` | Match, Round-Robin, Swiss crosstables & live standings (Buchholz, SB, TPR, ΔElo) |
| `src/aliases.rs` | Unified player alias resolution |
| `src/file_dialog.rs` | Non-blocking threaded native OS file dialogs (`rfd`) |
| `src/recent.rs` | In-memory recent-game trees and move-trend statistics |
| `src/wiki.rs`, `src/country.rs`, `src/flags.rs`, `src/titles.rs`, `src/fide.rs` | Wikipedia/Wikidata enrichment, historical 1800–present federations & 4:3 flags, title timelines, live FIDE ratings |
| `src/photos.rs` | Optional BPF1 player-photo pack reader, alias/custom WebP portrait resolver |
| `src/champions.rs` | World-champion table and classical/FIDE lineage matching for the crown |
| `src/setup.rs` & `src/image_import.rs` | Position setup dialog and offline position recognition from images (default `image-import` feature) |
| `src/session.rs` | Editable ordered session, database views, reorder/merge, PGN export |
| `src/settings.rs` | Persistent engine, cloud, reference-database, display, and preparation settings |
| `src/review.rs` | Sequential game review, clock-pacing summaries, move grading, eval chart data |
| `src/print/` | Backend-neutral print document, SVG board diagrams, Typst renderer and bundle writer |
| `src/app.rs` | egui application, tabs, preparation flow, `Operate`-mode UI cards |
| `src/ui/fonts.rs` | Embedded DejaVu Sans fallback for chess symbols |
| `docs/` | Data safety, position-index format, preparation model, SCID/CBH readers, provenance audit, photo provenance |

## Roadmap

The full roadmap — including **planned features**, **upcoming work**, **release history**, **completed milestones**, and **how to suggest features** — lives in **[ROADMAP.md](ROADMAP.md)**.

- **[Suggest a Feature](https://github.com/Lakis01/Brett/issues/new?template=feature_request.yml)**
- **[Send Compiled Feedback & Ideas](https://github.com/Lakis01/Brett/issues/new?template=feedback_and_ideas.yml)**
- **[Share a Handcrafted Position Search Filter (JSON)](https://github.com/Lakis01/Brett/issues/new?template=position_filter.yml)**
- **[Report a Bug](https://github.com/Lakis01/Brett/issues/new?template=bug_report.yml)**

## Data safety

Source PGN, SCID, classic CBH, and 2CBH collections are **read-only**. Brett
opens them for reading only, and exports to any of these formats are writable.
Derived indexes and imported games go to `$XDG_CACHE_HOME/brett/`, and
personal preferences go to `$XDG_CONFIG_HOME/brett/`; nothing is written next
to a source database. PGN exports default to the home directory, refuse to
overwrite the open source file, and refuse targets inside the protected source
roots. The conventional
`$HOME/Chess Databases` and `$HOME/Downloads/CBH` directories are protected
automatically when they exist; add more with `BRETT_READ_ONLY_ROOTS`.

The Lichess reference token, if configured, lives in `references.json` in the
config directory, or in `BRETT_LICHESS_TOKEN`. Do not commit either. The ICCF
database is redistributed under its non-sale notice; see
[ICCF_NOTICE.md](ICCF_NOTICE.md).
See [docs/DATA_SAFETY.md](docs/DATA_SAFETY.md) and
[CONTRIBUTING.md](CONTRIBUTING.md#secrets-and-personal-settings).

## Third-party assets and references

The piece images in `assets/pieces/` are the **cburnett** set by
Colin M. L. Burnett, licensed **CC BY-SA 3.0**, converted from the SVG sources
in the [Lichess repository](https://github.com/lichess-org/lila/tree/master/public/piece/cburnett).
See `assets/pieces/README.md`.

The embedded fallback font is **DejaVu Sans**, under the Bitstream Vera /
DejaVu licence. See `assets/fonts/README.md`.

The SCID and classic CBH readers are independent implementations written from
published on-disk formats. The SCID source tree and the AGPL ChessBase bridge
were used as format references only; no code from either is linked or copied.
See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

The optional player-photo pack can be generated from Scid's
`Player_photos.zip` (`scid/PlayerData/Player_photos.zip`), which remains
strictly uncommitted due to copyright and attribution concerns—even when
free-to-use portraits exist (for example on Wikipedia), scraping batches of
images without ironclad, verified attribution carries strict legal liability
in jurisdictions with aggressive copyright enforcement. See
[docs/PHOTOS.md](docs/PHOTOS.md) and
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md#scid-player-photos-optional-not-distributed).

## Licence

Brett's original application code is **MIT** — see [LICENSE](LICENSE) and the [Licensing summary table](#licensing) above. The piece artwork remains CC BY-SA 3.0, the embedded font remains under its own licence, and the optional ICCF correspondence database (hosted separately) remains under ICCF's Non-Commercial / No-Resale terms.

Brett links only MIT/permissive runtime dependencies, with `cozy-chess` 0.3.4
for chess rules, a Brett-owned streaming PGN parser, and a Brett-owned Polyglot
Zobrist hash. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and
[docs/GPL_OPTIONS.md](docs/GPL_OPTIONS.md).

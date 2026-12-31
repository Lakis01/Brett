//! Diagnostic helper: write a PGN file as a SCID database.
//!
//! Usage: cargo run --example scid_export -- input.pgn output.si4
//!        cargo run --example scid_export -- input.pgn output.si3
//!
//! The output extension selects the layout (`.si3` for the legacy SCID3
//! triple). This is useful for validating the native writer with independent
//! SCID tools (`scidpgn`, `scidt`, or the SCID 4.x GUI).

use std::path::PathBuf;

use brett::{domain, scid};

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        eprintln!("usage: scid_export input.pgn output.si4|si3");
        std::process::exit(2);
    };
    let version = if output
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("si3"))
    {
        scid::ScidVersion::V3
    } else {
        scid::ScidVersion::V4
    };

    let games = match domain::parse_pgn_file(&input) {
        Ok(games) => games,
        Err(err) => {
            eprintln!("{}: {err:#}", input.display());
            std::process::exit(1);
        }
    };
    let description = format!(
        "Brett export: {}",
        output
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "SCID".to_string())
    );
    match scid::write_database_with_version(
        &output,
        &description,
        version,
        games.into_iter().map(Ok),
    ) {
        Ok(report) => println!(
            "{}: {} games, {} bytes",
            output.display(),
            report.games,
            report.bytes
        ),
        Err(err) => {
            eprintln!("{}: {err:#}", output.display());
            std::process::exit(1);
        }
    }
}

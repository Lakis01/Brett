//! Diagnostic helper: write a PGN file as a ChessBase `.cbv` archive.
//!
//! Usage: cargo run --example cbv_export -- input.pgn output.cbv
//!
//! Useful for validating the packed archive with independent readers
//! (ChessBase itself, or any `.cbv`-aware tool).

use std::path::PathBuf;

use brett::{cbv, domain};

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        eprintln!("usage: cbv_export input.pgn output.cbv");
        std::process::exit(2);
    };

    let games = match domain::parse_pgn_file(&input) {
        Ok(games) => games,
        Err(err) => {
            eprintln!("{}: {err:#}", input.display());
            std::process::exit(1);
        }
    };
    match cbv::write_database(&output, games.into_iter().map(Ok)) {
        Ok(report) => println!(
            "{}: {} games, {} members, {} bytes (decoded {})",
            output.display(),
            report.games,
            report.members,
            report.bytes,
            report.decoded_bytes
        ),
        Err(err) => {
            eprintln!("{}: {err:#}", output.display());
            std::process::exit(1);
        }
    }
}

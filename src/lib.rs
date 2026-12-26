//! Brett: native Linux chess preparation workspace.
//!
//! The library crate exists so the domain model and UI can be tested without
//! starting a window. The binary is a thin wrapper around [`app::App`].

pub mod account_finder;
pub mod aliases;
pub mod analysis_cache;
pub mod app;
pub mod batch_sweep;
pub mod book;
pub mod cbh;
pub mod cbv;
pub mod champions;
pub mod chess;
pub mod clock_analysis;
pub mod cloud;
pub mod country;
pub mod crosstable;
pub mod domain;
pub mod eco;
pub mod engine;
pub mod eval;
pub mod evaluation;
pub mod fide;
pub mod file_dialog;
pub mod flags;
pub mod guiding;
pub mod image_import;
pub mod league_import;
pub mod library;
pub mod live;
pub mod my_games;
pub mod news;
pub mod online;
pub mod pgn;
pub mod photos;
pub mod players;
pub mod position;
pub mod prep_intel;
pub mod print;
pub mod puzzles;
pub mod recent;
pub mod repertoire;
pub mod review;
pub mod review_book;
pub mod scid;
pub mod search;
pub mod session;
pub mod settings;
pub mod setup;
pub mod srs_drills;
pub mod structure_plans;
pub mod tablebase;
#[doc(hidden)]
pub mod test_data;
pub mod titles;
pub mod twic;
pub mod twocbh;
pub mod ui;
pub mod wiki;

//! Original educational structure plans backed by classical Grandmaster games
//! mined from Mega Database 2026 via motif-targeted selection and Stockfish
//! clarity auditing.
//!
//! All prose descriptions use original chess terminology grounded directly in
//! the verified game sequence shown on the mini-board.

use crate::chess::{Color, Fen, Piece, Position as _, Role, San, Square};
use crate::search::{AtomPredicate, StructureFamily, StructurePreset};

/// Unique identifier for a [`StructurePlan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanId {
    pub family: StructureFamily,
    pub side: Color,
    pub plan_number: u8,
}

/// Chronological search specification compiled from a [`StructurePlan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanSearchSpec {
    pub base_structure: Option<StructurePreset>,
    pub base_flipped: bool,
    pub stages: Vec<Vec<AtomPredicate>>,
}

/// Animated multi-step piece trajectory rendered on the illustrative preview board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimatedManeuver {
    pub piece: Piece,
    pub waypoints: &'static [Square],
}

/// One typical strategic plan belonging to a [`StructureFamily`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructurePlan {
    pub family: StructureFamily,
    pub side: Color,
    pub plan_number: u8,
    pub title: &'static str,
    pub summary: &'static str,
    pub setup_fen: &'static str,
    pub search_preset: Option<StructurePreset>,
    pub presets: &'static [StructurePreset],
    pub game_label: &'static str,
    pub green_squares: &'static [Square],
    pub gold_squares: &'static [Square],
    pub arrows: &'static [(Square, Square)],
    /// Optional gold projected arrow(s) hinting at the next thematic move/target.
    pub hint_arrows: &'static [(Square, Square)],
    pub animated_maneuver: Option<AnimatedManeuver>,
    /// Sequence of legal SAN moves played out on `setup_fen` in the mini-board preview.
    pub animated_moves: &'static [&'static str],
    /// Zero-based ply indices inside `animated_moves` that represent neutral
    /// bridging moves (fast-forwarded in the animation and skipped in search stages).
    pub fast_forward_plies: &'static [usize],
}

impl StructurePlan {
    #[must_use]
    pub const fn id(&self) -> PlanId {
        PlanId {
            family: self.family,
            side: self.side,
            plan_number: self.plan_number,
        }
    }
}

const WK: Piece = Piece::new(Color::White, Role::King);
const WQ: Piece = Piece::new(Color::White, Role::Queen);
const WR: Piece = Piece::new(Color::White, Role::Rook);
const WB: Piece = Piece::new(Color::White, Role::Bishop);
const WN: Piece = Piece::new(Color::White, Role::Knight);
const WP: Piece = Piece::new(Color::White, Role::Pawn);
const BK: Piece = Piece::new(Color::Black, Role::King);
const BQ: Piece = Piece::new(Color::Black, Role::Queen);
const BR: Piece = Piece::new(Color::Black, Role::Rook);
const BB: Piece = Piece::new(Color::Black, Role::Bishop);
const BN: Piece = Piece::new(Color::Black, Role::Knight);
const BP: Piece = Piece::new(Color::Black, Role::Pawn);

static PLANS: &[StructurePlan] = &[
    // --- STONEWALL ---
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::White,
        plan_number: 1,
        title: "Bc1-d2-e1-h4 bishop transfer",
        summary: "This classic multi-move maneuver transfers the dark-squared bishop outside the c3-d4-e3-f4 pawn chain via d2 and e1 to h4—contesting Black's f6-knight or dark-squared bishop while connecting the rooks. Drawn from Kunin – Nisipeanu, 2019.",
        setup_fen: "rn1qbrk1/pp4pp/2pbpn2/3p1p2/2PP1P2/2N1PN2/PPQ1B1PP/R1B2RK1 w - - 7 10",
        search_preset: Some(StructurePreset::StonewallBd2e1h4),
        presets: &[StructurePreset::StonewallBd2e1h4, StructurePreset::StonewallAny],
        game_label: "Kunin – Nisipeanu, 2019",
        green_squares: &[Square::H4],
        gold_squares: &[Square::C1, Square::D2, Square::E1],
        arrows: &[(Square::C1, Square::D2), (Square::D2, Square::E1), (Square::E1, Square::H4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Bd2", "Nbd7", "Be1", "Bh5", "Bh4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::White,
        plan_number: 2,
        title: "Establish outpost knight on e5",
        summary: "With pawns anchored on c3, d4, e3, and f4, e5 becomes a permanent outpost that Black cannot easily challenge without loosening the kingside. Rerouting the knight from d2 via f3 straight into e5 cements central control. Example: Dubov – Zhu, 2023.",
        setup_fen: "r1q2r2/1b1n1pkp/1p2p1p1/p1pp4/P2P1P2/2PBP2P/1P1NQ1P1/R4RK1 w - - 3 20",
        search_preset: Some(StructurePreset::StonewallClassic),
        presets: &[StructurePreset::StonewallClassic, StructurePreset::StonewallAny],
        game_label: "Dubov – Zhu, 2023",
        green_squares: &[Square::E5],
        gold_squares: &[Square::D4, Square::F4],
        arrows: &[(Square::D2, Square::F3), (Square::F3, Square::E5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nf3", "Ba6", "Ne5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::White,
        plan_number: 3,
        title: "Kingside rook lift (Rf1-f3-h3/g3)",
        summary: "Once the center is stabilized by the c3-d4-e3-f4 wedge and Ne5, lifting the rook via Rf1-f3-h3 shifts attacking weight straight toward Black's king. Coordinating the rook lift on the third rank builds direct pressure down the h-file. Example: Artemiev – Anand, 2019.",
        setup_fen: "rn3rk1/p1p1qpp1/1p1np2p/3pN3/3P1P2/2PQP3/PP1N2PP/R3K2R w KQ - 2 15",
        search_preset: Some(StructurePreset::StonewallClassic),
        presets: &[StructurePreset::StonewallClassic, StructurePreset::StonewallAny],
        game_label: "Artemiev – Anand, 2019",
        green_squares: &[Square::H3, Square::G3],
        gold_squares: &[Square::F3, Square::F4],
        arrows: &[(Square::F1, Square::F3), (Square::F3, Square::H3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["O-O", "Nd7", "Rf3", "Nf6", "Rh3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::White,
        plan_number: 4,
        title: "Kingside expansion (g2-g4-g5 / Qh5)",
        summary: "With the central wedge fixed by c3-d4-e3-f4 and Ne5, White attacks straight against the castled king by pushing g2-g4-g5. Opening the kingside invites the queen into h5 and prepares a decisive third-rank rook lift with Rf3. Example: Le – Ilinca, 2026.",
        setup_fen: "r1b2rk1/1p2npp1/p2qpn1p/2ppN3/3P1P2/2PBP3/PP1NQ1PP/R4RK1 w - - 1 15",
        search_preset: Some(StructurePreset::StonewallClassic),
        presets: &[StructurePreset::StonewallClassic, StructurePreset::StonewallAny],
        game_label: "Le – Ilinca, 2026",
        green_squares: &[Square::G5, Square::H5],
        gold_squares: &[Square::G4, Square::F3],
        arrows: &[(Square::G2, Square::G4), (Square::G4, Square::G5), (Square::E2, Square::H5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["g4", "Nd7", "g5", "hxg5", "Qh5", "Nf5", "Rf3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::Black,
        plan_number: 1,
        title: "Trade the bad bishop (...b6 & ...Ba6)",
        summary: "Black's light-squared bishop sits cramped behind the d5-e6-f5 pawn chain. Pushing ...b6 and posting the bishop on a6 prepares to exchange it along the open a6-f1 diagonal, immediately easing the spatial squeeze without drifting into side plans. Example: Kempinski – Krasenkow, 2026.",
        setup_fen: "rnbq1rk1/pp4pp/2pbpn2/3p1p2/2PP4/5NP1/PPQNPPBP/R1B2RK1 b - - 6 8",
        search_preset: Some(StructurePreset::StonewallAny),
        presets: &[StructurePreset::StonewallBadBishopTrade, StructurePreset::StonewallAny],
        game_label: "Kempinski – Krasenkow, 2026",
        green_squares: &[Square::A6],
        gold_squares: &[Square::B6, Square::C8],
        arrows: &[(Square::B7, Square::B6), (Square::C8, Square::A6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["b6", "Ne1", "Ba6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::Black,
        plan_number: 2,
        title: "Outpost ...Ne4 & queenside clamp (...c5-c4)",
        summary: "To counter White's central wedge, Black anchors a knight on the mirroring outpost e4 before expanding on the queenside with ...c5-c4. Occupying e4 blocks key attacking lines while clamping White's queenside bishops. Example: Kramnik – Yanchenko, 2023.",
        setup_fen: "r2qk2r/pp1n1pbp/4pn2/2pp1p2/3P1P2/2PBPN1P/PP4P1/R1B1QRK1 b kq - 1 13",
        search_preset: Some(StructurePreset::StonewallC5Break),
        presets: &[StructurePreset::StonewallC5Break, StructurePreset::StonewallAny],
        game_label: "Kramnik – Yanchenko, 2023",
        green_squares: &[Square::C5, Square::E4],
        gold_squares: &[Square::D5, Square::F5],
        arrows: &[(Square::F6, Square::E4), (Square::C5, Square::C4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Ne4", "Kh2", "Rg8", "Bd2", "c4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::Black,
        plan_number: 3,
        title: "Central counterplay (...b6, ...Bb7 & ...c6-c5)",
        summary: "When White locks onto e5 without cracking the center first, Black can dismantle the Stonewall wedge with ...b6, ...Bb7, and a well-timed ...c6-c5 break. Challenging d4 frees the light-squared bishop along the long diagonal and shifts the game onto active central lines. Example: Harika – Adams, 2010.",
        setup_fen: "1brr2k1/pb2q1pp/1pp1p3/3pNp2/2PPn3/1P2P1P1/PBQ2PBP/2RR2K1 b - - 0 21",
        search_preset: Some(StructurePreset::StonewallC5Break),
        presets: &[StructurePreset::StonewallC5Break, StructurePreset::StonewallAny],
        game_label: "Harika – Adams, 2010",
        green_squares: &[Square::C5, Square::D4],
        gold_squares: &[Square::B6, Square::B7],
        arrows: &[(Square::C6, Square::C5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["c5", "Qe2", "cxd4", "exd4", "Bxe5", "dxe5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::Black,
        plan_number: 4,
        title: "Reroute bad bishop (...Bd7-e8-h5)",
        summary: "Because the d5-e6-f5 pawns hem in Black's light-squared bishop, a standard maneuver drops it back via d7 and e8 so it can emerge actively on h5 or g6. From there it contests the key dark squares while ...Nc6 challenges White's central grip. Example: Aronian – Tomashevsky, 2013.",
        setup_fen: "rnb2rk1/pp2q1pp/2pbpn2/3pNp2/2PP4/1P1BP3/PB3PPP/RN1Q1RK1 b - - 4 9",
        search_preset: Some(StructurePreset::StonewallNc6),
        presets: &[StructurePreset::StonewallNc6, StructurePreset::StonewallAny],
        game_label: "Aronian – Tomashevsky, 2013",
        green_squares: &[Square::E8, Square::H5],
        gold_squares: &[Square::C8, Square::D7],
        arrows: &[(Square::C8, Square::D7), (Square::D7, Square::E8)],
        hint_arrows: &[(Square::E8, Square::H5)],
        animated_maneuver: None,
        animated_moves: &["Bd7", "Nc3", "Be8", "cxd5", "cxd5", "Rc1", "Nc6"],
        fast_forward_plies: &[3, 4, 5],
    },
    // --- BADEWANNE ---
    StructurePlan {
        family: StructureFamily::Badewanne,
        side: Color::White,
        plan_number: 1,
        title: "Central e3-e4 push from the bathtub",
        summary: "From the compact bathtub shell with pawns on d3 and e3, White waits until the pieces are coordinated before pushing e3-e4. The central thrust frees the dark-squared bishop and challenges Black's grip on the light squares. Example: Kramnik – Grischuk, 2020.",
        setup_fen: "r2q1rk1/1p1b2bp/n1pp1np1/p3pp2/2P2P2/1PNPP1P1/PB1QN1BP/R3K2R w KQ - 1 12",
        search_preset: Some(StructurePreset::BadewanneCentral),
        presets: &[StructurePreset::BadewanneCentral, StructurePreset::BadewanneAny],
        game_label: "Kramnik – Grischuk, 2020",
        green_squares: &[Square::E4],
        gold_squares: &[Square::C4, Square::D3, Square::F4],
        arrows: &[(Square::E3, Square::E4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["O-O", "Re8", "e4", "Nc5", "Rae1"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Badewanne,
        side: Color::White,
        plan_number: 2,
        title: "Kingside f4-f5 flank expansion",
        summary: "Keeping the d3-e3 center flexible, White pushes f4-f5 straight against Black's kingside barrier. The advance gains space, opens lines along the f-file, and leaves Black deciding between conceding dark squares or passive defense. Example: Aronian – Carlsen, 2019.",
        setup_fen: "1r3rk1/5pbp/2np2p1/pppNp3/2P2P2/1P1PP1Pq/PB1Q3P/2KR3R w - - 0 17",
        search_preset: Some(StructurePreset::BadewanneAny),
        presets: &[StructurePreset::BadewanneCentral, StructurePreset::BadewanneAny, StructurePreset::BadewanneFlexibleRim],
        game_label: "Aronian – Carlsen, 2019",
        green_squares: &[Square::F5],
        gold_squares: &[Square::D3, Square::E3, Square::F4],
        arrows: &[(Square::F4, Square::F5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Rhf1", "a4", "f5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Badewanne,
        side: Color::Black,
        plan_number: 1,
        title: "Central ...d5 break against the bathtub",
        summary: "To stop White from expanding freely from the compact pawn shell, Black strikes in the center with ...d5. Contesting the middle forces White to commit the rim pawns early and brings Black's pieces into open lines. Example: Maghsoodloo – Carlsen, 2025.",
        setup_fen: "2r2rk1/p2qppb1/1p1p1n1p/2p3p1/1PP2P2/P1NPP1P1/3BQ2P/1R3RK1 b - - 0 16",
        search_preset: Some(StructurePreset::BadewanneAny),
        presets: &[StructurePreset::BadewanneAny, StructurePreset::BadewanneCentral],
        game_label: "Maghsoodloo – Carlsen, 2025",
        green_squares: &[Square::D5],
        gold_squares: &[Square::C5, Square::E5],
        arrows: &[(Square::D6, Square::D5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["cxb4", "axb4", "d5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Badewanne,
        side: Color::Black,
        plan_number: 2,
        title: "Flank restriction & counterplay (...b5 / ...f4)",
        summary: "Against the restrained bathtub formation, Black expands on the flank with ...b5 to claim space and keep White's pieces tied down. Gaining room on the queenside restricts White's central breaks and activates Black's rooks. Example: Artemiev – Mamedyarov, 2020.",
        setup_fen: "r2r2k1/1q2bppp/pp2pn2/n1p5/2P2PP1/2NPP3/PB2Q2P/R3NRK1 b - - 0 16",
        search_preset: Some(StructurePreset::BadewanneFlexibleRim),
        presets: &[StructurePreset::BadewanneFlexibleRim, StructurePreset::BadewanneAny],
        game_label: "Artemiev – Mamedyarov, 2020",
        green_squares: &[Square::B5],
        gold_squares: &[Square::D6, Square::E6],
        arrows: &[(Square::B6, Square::B5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["b5", "g5", "Ne8"],
        fast_forward_plies: &[],
    },
    // --- CARLSBAD ---
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 1,
        title: "Minority attack (b2-b4-b5)",
        summary: "The signature Carlsbad plan pushes the queenside minority with b4-b5 to provoke a structural concession at c6. Whether Black allows bxc6 or tries to block, White aims to leave a backward pawn on a half-open file. Example: Carlsen – Topalov, 2015.",
        setup_fen: "r1b1k2r/pp1n1pb1/2p2qpp/3p4/3P4/2N1PN2/PP2BPPP/2RQK2R w Kkq - 0 11",
        search_preset: Some(StructurePreset::CarlsbadAny),
        presets: &[StructurePreset::CarlsbadMinorityAttack, StructurePreset::CarlsbadAny],
        game_label: "Carlsen – Topalov, 2015",
        green_squares: &[Square::B5, Square::C6],
        gold_squares: &[Square::B4, Square::D4, Square::E3],
        arrows: &[(Square::B2, Square::B4), (Square::B4, Square::B5)],
        hint_arrows: &[(Square::B5, Square::C6)],
        animated_maneuver: None,
        animated_moves: &["b4", "a6", "a4", "O-O", "b5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 2,
        title: "Central f3 + e4 break",
        summary: "When the queenside is well defended, White switches gears and builds central weight with f3 and e3-e4. Breaking in the center mobilizes the bishops and creates attacking prospects before Black's pieces regroup. Example: Anand – Jakovenko, 2009.",
        setup_fen: "r4rk1/p2nnppp/1ppq4/3p4/3P4/2NQPP2/PP2N1PP/R4RK1 w - - 1 14",
        search_preset: Some(StructurePreset::CarlsbadF3E4),
        presets: &[StructurePreset::CarlsbadF3E4, StructurePreset::CarlsbadCentralE4, StructurePreset::CarlsbadAny],
        game_label: "Anand – Jakovenko, 2009",
        green_squares: &[Square::E4],
        gold_squares: &[Square::F3, Square::D4],
        arrows: &[(Square::E3, Square::E4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Rad1", "f5", "Ng3", "Rae8", "e4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 3,
        title: "Half-open e-file & Ne5 outpost",
        summary: "Operating along the half-open e-file with Re1, White drops a knight into the outpost square e5. Backing up e5 with central control puts steady pressure on Black's kingside and ties down defensive pieces. Example: Praggnanandhaa – Caruana, 2026.",
        setup_fen: "rnbqr1k1/pp2bppp/2p2n2/3p4/3P4/2NBPN2/PP3PPP/R1BQ1RK1 w - - 2 9",
        search_preset: Some(StructurePreset::CarlsbadNoFianchettoBoth),
        presets: &[StructurePreset::CarlsbadAny, StructurePreset::CarlsbadNoFianchettoBoth],
        game_label: "Praggnanandhaa – Caruana, 2026",
        green_squares: &[Square::E5],
        gold_squares: &[Square::E1, Square::D4],
        arrows: &[(Square::F1, Square::E1), (Square::F3, Square::E5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Qc2", "Bd6", "Re1", "Bg4", "Ne5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 4,
        title: "Restrain ...b5 & occupy c5 (a4 / Na4-c5)",
        summary: "If Black plays flexibly against the minority attack, White restrains ...b5 and steers a knight via a4 toward c5. Controlling the c5 outpost clamps down on Black's queenside and threatens to open the c-file favorably. Example: Wang – Leko, 2009.",
        setup_fen: "rnb2rk1/pp3pb1/2p2qpp/3p4/3P4/2NBPN2/PP3PPP/R2Q1RK1 w - - 0 11",
        search_preset: Some(StructurePreset::CarlsbadBlackFianchetto),
        presets: &[StructurePreset::CarlsbadAny, StructurePreset::CarlsbadBlackFianchetto],
        game_label: "Wang – Leko, 2009",
        green_squares: &[Square::C5, Square::A4],
        gold_squares: &[Square::B5, Square::D4],
        arrows: &[(Square::C3, Square::A4), (Square::A4, Square::C5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["b4", "Be6", "Na4", "Nd7", "Rc1", "Rfc8", "Nc5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 1,
        title: "Plant ...Ne4 outpost & kingside attack",
        summary: "Black's primary antidote in the Carlsbad is planting a knight on e4 backed by the rook on the e-file. From e4 the knight interferes with White's coordination and prepares a rook lift toward the kingside. Example: Giri – Radjabov, 2020.",
        setup_fen: "r4rk1/pb1n2pp/1ppq1n2/3p1p2/3P4/1PN1PNP1/P4PBP/R1Q2RK1 b - - 0 14",
        search_preset: Some(StructurePreset::CarlsbadWhiteFianchetto),
        presets: &[StructurePreset::CarlsbadAny, StructurePreset::CarlsbadWhiteFianchetto],
        game_label: "Giri – Radjabov, 2020",
        green_squares: &[Square::E4],
        gold_squares: &[Square::D5, Square::C6],
        arrows: &[(Square::F6, Square::E4), (Square::A8, Square::E8)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Ne4", "Qb2", "Rae8", "Rac1", "Rf6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 2,
        title: "Counter-clamp ...b5 & ...Nc4 outpost",
        summary: "By advancing ...b5 before White completes the minority attack, Black opens space on the queenside and routes the knight via b6 toward c4. Controlling c4 disrupts White's pawn advance and keeps active piece play on the wing. Example: Batsiashvili – Eljanov, 2017.",
        setup_fen: "1nr1r1k1/pq3pb1/1pp2np1/3pN2p/QP1P4/4PPN1/P5PP/B1R1R1K1 b - - 4 21",
        search_preset: Some(StructurePreset::CarlsbadAny),
        presets: &[StructurePreset::CarlsbadAny, StructurePreset::CarlsbadMinorityAttack],
        game_label: "Batsiashvili – Eljanov, 2017",
        green_squares: &[Square::C4, Square::B5],
        gold_squares: &[Square::C6, Square::D5],
        arrows: &[(Square::B6, Square::B5), (Square::D7, Square::B6)],
        hint_arrows: &[(Square::B6, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["b5", "Qb3", "Nbd7", "a4", "Nb6", "axb5", "cxb5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 3,
        title: "Liberating ...c6-c5 break",
        summary: "Preparing ...b6 and striking with ...c6-c5 transforms the Carlsbad pawn skeleton and challenges White's d4-anchor. When well timed, the break releases Black's bishops and steers the game into open central play. Example: Firouzja – Dominguez Perez, 2022.",
        setup_fen: "rnbqr1k1/pp3ppp/2pb1n2/3p4/3P4/P1NBP3/1PQBNPPP/R3K2R b KQ - 3 10",
        search_preset: Some(StructurePreset::CarlsbadAny),
        presets: &[StructurePreset::CarlsbadAny],
        game_label: "Firouzja – Dominguez Perez, 2022",
        green_squares: &[Square::C5],
        gold_squares: &[Square::D5, Square::D4],
        arrows: &[(Square::B7, Square::B6), (Square::C6, Square::C5)],
        hint_arrows: &[(Square::C5, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["b6", "f3", "c5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 4,
        title: "Trade light-squared bishops (...Bf5)",
        summary: "Trading off light-squared bishops via ...Bf5 and ...Bxd3 removes White's most dangerous attacking piece. With the b1-h7 diagonal neutralized, Black enjoys smoother piece coordination and far fewer worries about kingside threats. Example: Niemann – Nakamura, 2024.",
        setup_fen: "rnbqk2r/1p2nppp/p1pb4/3p4/3P4/2NBP1B1/PP3PPP/R2QK1NR b KQkq - 4 8",
        search_preset: Some(StructurePreset::CarlsbadAny),
        presets: &[StructurePreset::CarlsbadAny],
        game_label: "Niemann – Nakamura, 2024",
        green_squares: &[Square::F5, Square::D3],
        gold_squares: &[Square::C8, Square::D5],
        arrows: &[(Square::C8, Square::F5), (Square::F5, Square::D3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Bf5", "Nf3", "Bxd3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 5,
        title: "Double-fianchetto central counterplay",
        summary: "In double-fianchetto Carlsbad setups, Black pairs the bishop on g7 with central pressure along the e-file and the ...Ne4 outpost. The combination contests the long diagonal while keeping queenside counterplay intact. Example: Artemiev – Wei, 2019.",
        setup_fen: "r2q1rk1/pb1n1pbp/1pp2np1/3p4/3P4/1PN1PNP1/PB3PBP/2RQ1RK1 b - - 0 12",
        search_preset: Some(StructurePreset::CarlsbadDoubleFianchetto),
        presets: &[StructurePreset::CarlsbadDoubleFianchetto, StructurePreset::CarlsbadAny],
        game_label: "Artemiev – Wei, 2019",
        green_squares: &[Square::E4],
        gold_squares: &[Square::D5, Square::C6],
        arrows: &[(Square::F8, Square::E8), (Square::F6, Square::E4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Re8", "Ne2", "Ne4", "Nf4", "Rc8"],
        fast_forward_plies: &[],
    },
    // --- IQP ---
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 1,
        title: "Central d4-d5 breakthrough",
        summary: "The isolated d-pawn's signature dynamic weapon is the central push d4-d5. When Black spends a tempo on the flank instead of keeping a firm blockade, d5 blasts open the e-file and hands White immediate piece activity aimed straight at the kingside. Example: Zvjaginsev – Vasquez, 2013.",
        setup_fen: "r1bq1rk1/4bppp/p1n1pn2/1p6/3P4/P1N2N2/BP3PPP/R1BQR1K1 w - - 0 13",
        search_preset: Some(StructurePreset::IqpDFile),
        presets: &[StructurePreset::IqpDFile, StructurePreset::IqpDynamic, StructurePreset::IqpVsEPawn, StructurePreset::IqpVsEPawnNoFianchetto, StructurePreset::IqpVsNoFianchetto, StructurePreset::IqpAnyCentralFile],
        game_label: "Zvjaginsev – Vasquez, 2013",
        green_squares: &[Square::D5, Square::H5],
        gold_squares: &[Square::D4],
        arrows: &[(Square::D4, Square::D5), (Square::D1, Square::H5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["d5", "exd5", "Nxd5", "Nxd5", "Qxd5", "Bb7", "Qh5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 2,
        title: "Establish Ne5 outpost & kingside battery",
        summary: "Anchored by the isolated d-pawn, White installs a knight on e5 and aims the pieces toward Black's castled king. Combining central occupation on e5 with pressure on the h7-square keeps Black on the defensive. Example: Gelfand – Wang, 2014.",
        setup_fen: "r1bq1rk1/pp2nppp/4pb2/3n4/3PB3/2N2N2/PP3PPP/R1BQR1K1 w - - 5 12",
        search_preset: Some(StructurePreset::IqpVsEPawnNoFianchetto),
        presets: &[StructurePreset::IqpDFile, StructurePreset::IqpVsEPawn, StructurePreset::IqpVsEPawnNoFianchetto, StructurePreset::IqpDynamic, StructurePreset::IqpVsNoFianchetto],
        game_label: "Gelfand – Wang, 2014",
        green_squares: &[Square::E5, Square::H7],
        gold_squares: &[Square::D4, Square::D3],
        arrows: &[(Square::D1, Square::D3), (Square::F3, Square::E5)],
        hint_arrows: &[(Square::D3, Square::H7)],
        animated_maneuver: None,
        animated_moves: &["Qd3", "h6", "Ne5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 3,
        title: "Third-rank rook lift (Re1-e3-g3/h3)",
        summary: "With the open files flanking the d4-pawn, lifting a rook to the third rank brings heavy artillery directly toward Black's king. Transferring via d3 to g3 creates concrete attacking threats down the kingside. Example: Tomashevsky – Balogh, 2012.",
        setup_fen: "2bq1rk1/2r1bppp/p3pn2/4N3/3P1B2/2N5/1P2QPPP/R2R2K1 w - - 0 19",
        search_preset: Some(StructurePreset::IqpDFile),
        presets: &[StructurePreset::IqpDFile, StructurePreset::IqpDynamic, StructurePreset::IqpVsEPawn, StructurePreset::IqpVsNoFianchetto],
        game_label: "Tomashevsky – Balogh, 2012",
        green_squares: &[Square::E3, Square::G3, Square::H3],
        gold_squares: &[Square::D4],
        arrows: &[(Square::D1, Square::D3), (Square::D3, Square::G3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Rd3", "Bb7", "Rg3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 4,
        title: "Neutralize fianchetto (Bg5 / Qd2-Bh6)",
        summary: "When Black adopts a kingside fianchetto against the IQP, White aligns Qd2 and Bh6 to challenge the defending g7-bishop. Eliminating Black's dark-squared defender exposes holes around the king and heightens White's initiative. Example: Sadorra – Swiercz, 2017.",
        setup_fen: "2bq1rk1/p3ppbp/1p4p1/3n2B1/3P4/5N1P/PP3PP1/3QRBK1 w - - 0 17",
        search_preset: Some(StructurePreset::IqpVsEPawnFianchetto),
        presets: &[StructurePreset::IqpVsFianchetto, StructurePreset::IqpVsEPawnFianchetto, StructurePreset::IqpDFile],
        game_label: "Sadorra – Swiercz, 2017",
        green_squares: &[Square::H6, Square::G7],
        gold_squares: &[Square::D4, Square::G5],
        arrows: &[(Square::D1, Square::D2), (Square::G5, Square::H6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Qd2", "Bb7", "Bh6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 5,
        title: "Panov c4-c5 queenside clamp",
        summary: "In the Panov formation, pushing c4-c5 clamps down on Black's queenside and prevents ...b6 or ...c5 counterplay. Fixing the center gives White a permanent space edge and secures the d6-square for future piece entry. Example: Kasparov – Anand, 1996.",
        setup_fen: "r1bqk2r/pp2bppp/2n1pn2/3p2B1/2PP4/2N2N2/PP3PPP/R2QKB1R w KQkq - 2 8",
        search_preset: Some(StructurePreset::PanovFormation),
        presets: &[StructurePreset::PanovFormation],
        game_label: "Kasparov – Anand, 1996",
        green_squares: &[Square::C5, Square::D6],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::C4, Square::C5), (Square::F1, Square::B5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["c5", "h6", "Bf4", "Ne4", "Bb5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::Black,
        plan_number: 1,
        title: "Blockade on d5 (...Nd5)",
        summary: "Black's classic positional anchor is occupying d5 with a knight right in front of the isolated pawn. From d5 the knight stops the d4-d5 push, controls vital central squares, and supports pressure down the c- and d-files. Example: Aronian – Dominguez Perez, 2010.",
        setup_fen: "r1bq1rk1/1p2bppp/p1n1p3/3n4/P1BPQ3/2N2N2/1P3PPP/R1BR2K1 b - - 4 12",
        search_preset: Some(StructurePreset::IqpBlockaded),
        presets: &[StructurePreset::IqpBlockaded, StructurePreset::IqpDFile, StructurePreset::IqpVsEPawn, StructurePreset::IqpVsEPawnNoFianchetto, StructurePreset::IqpVsNoFianchetto, StructurePreset::IqpAnyCentralFile],
        game_label: "Aronian – Dominguez Perez, 2010",
        green_squares: &[Square::D5],
        gold_squares: &[Square::D4],
        arrows: &[(Square::F6, Square::D5), (Square::E7, Square::F6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nf6", "Qe2", "Nd5", "Bd2", "Bf6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::Black,
        plan_number: 2,
        title: "Trade minor pieces toward an IQP endgame",
        summary: "Every minor piece exchanged drains attacking energy from the side with the isolated pawn. By trading bishops cleanly on b5 and g3, Black neutralizes White's initiative and exposes the isolated pawn as a long-term endgame target. Example: Karjakin – Carlsen, 2019.",
        setup_fen: "r2q1rk1/pp1b2pp/1n1bpp2/1B6/1n1P3B/1QN2N2/PP3PPP/R4RK1 b - - 5 14",
        search_preset: Some(StructurePreset::IqpVsEPawn),
        presets: &[StructurePreset::IqpDFile, StructurePreset::IqpVsEPawn],
        game_label: "Karjakin – Carlsen, 2019",
        green_squares: &[Square::D4, Square::D5],
        gold_squares: &[Square::E6],
        arrows: &[(Square::D7, Square::B5), (Square::D6, Square::G3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Re8", "Bg3", "Bxb5", "Nxb5", "Bxg3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::Black,
        plan_number: 3,
        title: "Fianchetto ...Bg7 pressure along the diagonal",
        summary: "With a kingside fianchetto, Black's king stays substantially safer than in non-fianchetto lines, pushing White to seek active attacking compensation for the slight pawn concession. Black keeps constant latent pressure along the g7-d4 diagonal while coordinating ...Re8 and active piece play. Example: Xiong – Shankland, 2026.",
        setup_fen: "r2q1rk1/pp4bp/2p2pp1/3b4/2NPn3/7P/PP2BPPB/R2Q1RK1 b - - 1 17",
        search_preset: Some(StructurePreset::IqpVsCPawnFianchetto),
        presets: &[StructurePreset::IqpVsFianchetto, StructurePreset::IqpVsCPawn, StructurePreset::IqpVsCPawnFianchetto, StructurePreset::IqpDFile],
        game_label: "Xiong – Shankland, 2026",
        green_squares: &[Square::D4, Square::G7],
        gold_squares: &[Square::E8, Square::D5],
        arrows: &[(Square::F8, Square::E8), (Square::F6, Square::F5)],
        hint_arrows: &[(Square::G7, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["Re8", "Re1", "f5", "f3", "Ng5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::Black,
        plan_number: 4,
        title: "Blockade d5 & contest open e-file (vs c-pawn)",
        summary: "Against an isolated d-pawn facing Black's c-pawn, the e-file stands wide open alongside the classic knight outpost on d5. With a knight planted on d5, bringing the rook to e8 directly contests the open file while clamping down on White's central initiative. Example: Peng – Xiu, 2026.",
        setup_fen: "r2q1rk1/bp3pp1/2p1b2p/p2n4/3P4/1B1Q1N1P/PP1B1PP1/R3R1K1 b - - 1 17",
        search_preset: Some(StructurePreset::IqpVsCPawnNoFianchetto),
        presets: &[StructurePreset::IqpVsCPawn, StructurePreset::IqpVsCPawnNoFianchetto, StructurePreset::IqpDFile],
        game_label: "Peng – Xiu, 2026",
        green_squares: &[Square::D5, Square::E8],
        gold_squares: &[Square::D4],
        arrows: &[(Square::F8, Square::E8)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Re8", "Re2", "Bb6", "Rae1", "a4"],
        fast_forward_plies: &[],
    },
    // --- HANGINGPAWNS ---
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::White,
        plan_number: 1,
        title: "Central d4-d5 push",
        summary: "Hanging pawns on c4 and d4 gain maximum punch when mobilized at the right moment. Advancing d4-d5 behind the rooks cracks open central files and threatens either a fierce attack or a dangerous passed pawn. Example: Karjakin – Kryvoruchko, 2015.",
        setup_fen: "2rr2k1/pq2bpp1/1p2pn1p/8/1nPP4/2N2NP1/PB2QP1P/3R1RK1 w - - 1 18",
        search_preset: Some(StructurePreset::HangingPawnsClassic),
        presets: &[StructurePreset::HangingPawnsClassic, StructurePreset::HangingPawnsDynamic, StructurePreset::HangingPawnsVsNoFianchetto],
        game_label: "Karjakin – Kryvoruchko, 2015",
        green_squares: &[Square::D5],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::F1, Square::E1), (Square::D4, Square::D5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Rfe1", "Bf8", "Ne5", "Nc6", "d5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::White,
        plan_number: 2,
        title: "Advance c4-c5 & seize space",
        summary: "Pushing c4-c5 converts the side-by-side duo into a spatial wedge that cramps Black's queenside and supports central knights. With c5 fixed, Black struggles to arrange undermining breaks without leaving dark-square holes. Example: Ivanchuk – Leko, 2012.",
        setup_fen: "r1bq1rk1/pp3pbp/4pnp1/n7/2PP4/2N3P1/P3NPBP/R1BQ1RK1 w - - 1 12",
        search_preset: Some(StructurePreset::HangingPawnsClassic),
        presets: &[StructurePreset::HangingPawnsClassic, StructurePreset::HangingPawnsDynamic, StructurePreset::HangingPawnsVsFianchetto],
        game_label: "Ivanchuk – Leko, 2012",
        green_squares: &[Square::C5],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::C4, Square::C5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["c5", "Bd7", "Rb1"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::White,
        plan_number: 3,
        title: "Kingside attack behind the center",
        summary: "Using the central space granted by the c4-d4 pair, White installs a knight on e5 and aims the queen to d3 toward the kingside. Keeping Black's breaks under lock and key lets White pivot directly toward attacking the enemy king. Example: Radjabov – Erigaisi, 2022.",
        setup_fen: "2qrr1k1/1b3pp1/1p2pn1p/8/2PP1b2/3B1N1P/1B2QPP1/3RR1K1 w - - 8 25",
        search_preset: Some(StructurePreset::HangingPawnsClassic),
        presets: &[StructurePreset::HangingPawnsClassic, StructurePreset::HangingPawnsDynamic, StructurePreset::HangingPawnsVsNoFianchetto],
        game_label: "Radjabov – Erigaisi, 2022",
        green_squares: &[Square::E5, Square::H7],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::F3, Square::E5), (Square::E2, Square::D3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Ne5", "Qc7", "Bb1", "Rc8", "Qd3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::Black,
        plan_number: 1,
        title: "Blockade & provoke an advance",
        summary: "Rather than letting the hanging pawns roll forward, Black presses them with pieces along the c-file and steers a knight to a5. Targeting c4 and contesting the blockade squares forces White onto the back foot. Example: Firouzja – Duda, 2024.",
        setup_fen: "rn1q1rk1/pb2bppp/1p2pn2/8/2PP4/2N2N2/PB2BPPP/R2Q1RK1 b - - 0 11",
        search_preset: Some(StructurePreset::HangingPawnsClassic),
        presets: &[StructurePreset::HangingPawnsClassic, StructurePreset::HangingPawnsVsNoFianchetto, StructurePreset::HangingPawnsDynamic],
        game_label: "Firouzja – Duda, 2024",
        green_squares: &[Square::A5],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::A8, Square::C8), (Square::C6, Square::A5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nc6", "Re1", "Rc8", "Rc1", "Na5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::Black,
        plan_number: 2,
        title: "Undermine duo with ...e5 or ...b5",
        summary: "Striking the hanging pawns with ...b5 (or ...e5) immediately undermines their mutual support. Once one pawn is forced to advance or capture, the neighboring pawn loses elasticity and becomes vulnerable along open files. Example: Zubov – Carlsen, 2019.",
        setup_fen: "r2q1rk1/1b3pbp/ppn1pnp1/8/2PP4/3B1N2/PB1NQPPP/3RR1K1 b - - 0 14",
        search_preset: Some(StructurePreset::HangingPawnsClassic),
        presets: &[StructurePreset::HangingPawnsClassic, StructurePreset::HangingPawnsVsFianchetto, StructurePreset::HangingPawnsDynamic],
        game_label: "Zubov – Carlsen, 2019",
        green_squares: &[Square::B5],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::B6, Square::B5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["b5", "c5", "Qc7"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::Black,
        plan_number: 3,
        title: "Simplify minor pieces to target c4/d4",
        summary: "With a kingside fianchetto, Black's king sits much safer, forcing White to fight harder for attacking compensation in exchange for the structural concession. Simplifying minor pieces and preparing ...e5 exposes the c4-d4 duo to frontal rook pressure. Example: Torre – Geller, 1981.",
        setup_fen: "3rrbk1/1bqn1ppp/1p2pn2/p7/P1PP4/3B1NN1/1B2QPPP/R2R2K1 b - - 3 17",
        search_preset: Some(StructurePreset::HangingPawnsClassic),
        presets: &[StructurePreset::HangingPawnsClassic, StructurePreset::HangingPawnsVsFianchetto, StructurePreset::HangingPawnsVsNoFianchetto],
        game_label: "Torre – Geller, 1981",
        green_squares: &[Square::C4, Square::D4],
        gold_squares: &[Square::B6, Square::E6],
        arrows: &[(Square::B7, Square::F3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["g6", "Re1", "Bg7", "Rac1", "Bxf3", "Qxf3", "e5"],
        fast_forward_plies: &[],
    },
    // --- MAROCZY ---
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::White,
        plan_number: 1,
        title: "Occupy d5 outpost (Nc3-d5)",
        summary: "White's c4 and e4 pawns leave a deep grip over d5, inviting the knight to leap in once Black commits the queen. Dropping Nd5 into the bind forces awkward concessions and keeps White's queenside clamps tight. Example: Carlsen – Gelfand, 2012.",
        setup_fen: "r2qk2r/1p1nppbp/p1np2p1/8/2P1P3/2N1QB1P/PP3PP1/R1B2RK1 w kq - 1 12",
        search_preset: Some(StructurePreset::MaroczyBindNoFianchetto),
        presets: &[StructurePreset::MaroczyBindAny, StructurePreset::MaroczyBindNoFianchetto],
        game_label: "Carlsen – Gelfand, 2012",
        green_squares: &[Square::D5],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::C3, Square::D5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Rd1", "O-O", "Be2", "Qa5", "Nd5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::White,
        plan_number: 2,
        title: "Kingside expansion (f4-f5 / e4-e5)",
        summary: "Once the queenside is locked down against ...b5 and the rooks stand on strong central files, White expands with f2-f4. Preparing f4-f5 pries open kingside lines while Black's pieces remain short of breathing room. Example: Ivanchuk – Carlsen, 2012.",
        setup_fen: "r1bq1rk1/1p2ppbp/p1np1np1/8/2PNP3/2N1B3/PP2BPPP/R2Q1RK1 w - - 5 10",
        search_preset: Some(StructurePreset::MaroczyBindNoFianchetto),
        presets: &[StructurePreset::MaroczyBindAny, StructurePreset::MaroczyBindNoFianchetto],
        game_label: "Ivanchuk – Carlsen, 2012",
        green_squares: &[Square::F5, Square::E5],
        gold_squares: &[Square::C4, Square::E4, Square::F4],
        arrows: &[(Square::F2, Square::F4)],
        hint_arrows: &[(Square::F4, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["Rc1", "Bd7", "Nb3", "Rc8", "f4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::White,
        plan_number: 3,
        title: "Queenside bind & spatial squeeze",
        summary: "Before launching any pawn break, White calmly consolidates the Maróczy bind with Be3, Rc1, and b3. Depriving Black of counterplay on both wings keeps the spatial advantage intact and prepares a slow squeeze. Example: Ponomariov – Le, 2013.",
        setup_fen: "r2qk2r/pp2ppbp/2bp1np1/8/2P1P3/2N3P1/PP3PBP/R1BQK2R w KQkq - 1 10",
        search_preset: Some(StructurePreset::MaroczyBindFianchetto),
        presets: &[StructurePreset::MaroczyBindAny, StructurePreset::MaroczyBindFianchetto],
        game_label: "Ponomariov – Le, 2013",
        green_squares: &[Square::C1, Square::B3],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::C1, Square::E3), (Square::A1, Square::C1), (Square::B2, Square::B3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["O-O", "O-O", "Be3", "Nd7", "Rc1", "a5", "b3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::Black,
        plan_number: 1,
        title: "Queenside ...b7-b5 counterbreak",
        summary: "Black's most ambitious counterbreak in the Maróczy bind prepares ...a6 and strikes c4 with ...b7-b5. Even if pawns are exchanged, opening the queenside frees the cramped pieces and activates the dark-squared bishop. Example: Deac – Aronian, 2024.",
        setup_fen: "r1bq1rk1/pp2ppbp/3p1np1/2n5/2P1P3/2N1BP2/PP1Q2PP/R3KBNR b KQ - 1 9",
        search_preset: Some(StructurePreset::MaroczyBindNoFianchetto),
        presets: &[StructurePreset::MaroczyBindAny, StructurePreset::MaroczyBindNoFianchetto],
        game_label: "Deac – Aronian, 2024",
        green_squares: &[Square::B5],
        gold_squares: &[Square::C4, Square::D6],
        arrows: &[(Square::A7, Square::A6), (Square::B7, Square::B5)],
        hint_arrows: &[(Square::B5, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["Be6", "Rc1", "a6", "b3", "b5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::Black,
        plan_number: 2,
        title: "Kingside ...f7-f5 counterstrike",
        summary: "When the queenside stays tightly clamped, Black fights back on the opposite wing with ...f7-f5. Challenging White's e4-pawn directly creates dynamic tension and opens the f-file for Black's rook and bishop. Example: Firouzja – Abdusattorov, 2025.",
        setup_fen: "r1b1k1nr/pp2ppbp/2np2p1/q7/2P1P3/2N1B3/PP2BPPP/RN1QK2R b KQkq - 1 11",
        search_preset: Some(StructurePreset::MaroczyBindNoFianchetto),
        presets: &[StructurePreset::MaroczyBindAny, StructurePreset::MaroczyBindNoFianchetto],
        game_label: "Firouzja – Abdusattorov, 2025",
        green_squares: &[Square::F5],
        gold_squares: &[Square::E4, Square::G6],
        arrows: &[(Square::F7, Square::F5)],
        hint_arrows: &[(Square::F5, Square::E4)],
        animated_maneuver: None,
        animated_moves: &["Nh6", "Nd2", "f5", "Nb3", "Qd8"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::Black,
        plan_number: 3,
        title: "Piece exchanges & ...Qa5 / ...Rc8 pressure",
        summary: "Active piece play relieves the space shortage inside the bind: swinging the queen to a5 and transferring the rook to c8 pressures White's queenside pawns directly. Putting immediate questions to c4 and a2 forces White off autopilot. Example: Kramnik – Ivanchuk, 2008.",
        setup_fen: "r2q1rk1/pp2ppbp/2bp1np1/8/2P1P3/2N1B1P1/PP3PBP/R2Q1RK1 b - - 4 11",
        search_preset: Some(StructurePreset::MaroczyBindAny),
        presets: &[StructurePreset::MaroczyBindAny, StructurePreset::MaroczyBindFianchetto],
        game_label: "Kramnik – Ivanchuk, 2008",
        green_squares: &[Square::A5, Square::C8],
        gold_squares: &[Square::D6, Square::G7],
        arrows: &[(Square::D8, Square::A5), (Square::F8, Square::C8)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Qa5", "a3", "Rfc8"],
        fast_forward_plies: &[],
    },
    // --- HEDGEHOG ---
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::White,
        plan_number: 1,
        title: "Queenside break (c4-c5 or b4-b5)",
        summary: "Against the patient sixth-rank shell, White shifts pieces toward the queenside and pushes b4-b5 to provoke pawn tension. Cracking the a6-b6 flank loosens Black's defensive web and opens entry squares for the rooks. Example: Ding – Kramnik, 2018.",
        setup_fen: "rn1q1rk1/1b3pbp/pp1ppnp1/8/2PNP3/2N3P1/PP3PBP/R1BQR1K1 w - - 0 12",
        search_preset: Some(StructurePreset::Hedgehog),
        presets: &[StructurePreset::Hedgehog, StructurePreset::HedgehogVsBg2],
        game_label: "Ding – Kramnik, 2018",
        green_squares: &[Square::B5],
        gold_squares: &[Square::C4, Square::D6],
        arrows: &[(Square::B4, Square::B5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["b3", "Nbd7", "Ba3", "Nc5", "b4", "Ncd7", "b5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::White,
        plan_number: 2,
        title: "Queenside probe (a4-a5)",
        summary: "Advancing a4-a5 tests the b6-pawn directly, forcing Black to keep the position tight or accept structural weaknesses. Combined with central rook placement, the probe puts steady practical pressure on the Hedgehog. Example: Gagunashvili – Belov, 2006.",
        setup_fen: "rn1qkb1r/1b3ppp/pp1ppn2/8/2PNP3/6P1/PP1N1PBP/R1BQ1RK1 w kq - 0 10",
        search_preset: Some(StructurePreset::HedgehogVsBg2),
        presets: &[StructurePreset::Hedgehog, StructurePreset::HedgehogVsBg2],
        game_label: "Gagunashvili – Belov, 2006",
        green_squares: &[Square::A5, Square::B6],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::A4, Square::A5)],
        hint_arrows: &[(Square::A5, Square::B6)],
        animated_maneuver: None,
        animated_moves: &["Re1", "Qc7", "a4", "Nbd7", "a5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::White,
        plan_number: 3,
        title: "Central/kingside build-up (f4 / e4-e5)",
        summary: "When Black's queenside stays solid, White builds kingside initiative and pushes f4-f5 to restrict the e6-pawn. Seizing space on the flank forces Black to react before arranging a liberating central break. Example: Caruana – Mamedyarov, 2010.",
        setup_fen: "r1qr2k1/1b1nbppp/pp1pp3/1N6/P1P1PP2/2Q1BB2/1P4PP/R4R1K w - - 0 17",
        search_preset: Some(StructurePreset::Hedgehog),
        presets: &[StructurePreset::Hedgehog],
        game_label: "Caruana – Mamedyarov, 2010",
        green_squares: &[Square::F5],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::F4, Square::F5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nd4", "Qc7", "f5", "e5", "Nb3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::Black,
        plan_number: 1,
        title: "Central ...d6-d5 liberating break",
        summary: "The dream release from the Hedgehog shell is timing the central strike ...d6-d5 once the rooks are lined up. Breaking open the center immediately activates Black's coiled bishops and turns White's space into targets. Example: Malakhov – Gelfand, 2004.",
        setup_fen: "q2r2k1/1b1n1pbp/pprpp1p1/6Bn/2P1P2Q/1PN3PP/P3NPB1/2RR2K1 b - - 13 23",
        search_preset: Some(StructurePreset::Hedgehog),
        presets: &[StructurePreset::Hedgehog, StructurePreset::HedgehogVsBg2],
        game_label: "Malakhov – Gelfand, 2004",
        green_squares: &[Square::D5],
        gold_squares: &[Square::D6, Square::E6],
        arrows: &[(Square::D6, Square::D5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Rdc8", "g4", "Nhf6", "a4", "R6c7", "f3", "d5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::Black,
        plan_number: 2,
        title: "Queenside ...b6-b5 counterbreak",
        summary: "Challenging White's c4-anchor with ...b6-b5 rips open the queenside and unleashes the light-squared bishop from b7. The reciprocal capture opens the a- and b-files with plenty of dynamic play for Black. Example: Oparin – Kramnik, 2023.",
        setup_fen: "1qrr1bk1/1b1n1ppp/pp1pp3/8/2P1P3/1PN1Q1PP/PB1R1PB1/3R2K1 b - - 1 19",
        search_preset: Some(StructurePreset::HedgehogVsBg2),
        presets: &[StructurePreset::Hedgehog, StructurePreset::HedgehogVsBg2],
        game_label: "Oparin – Kramnik, 2023",
        green_squares: &[Square::B5],
        gold_squares: &[Square::A6, Square::B6, Square::C4],
        arrows: &[(Square::B6, Square::B5), (Square::A6, Square::B5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Ba8", "Ne2", "b5", "cxb5", "axb5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::Black,
        plan_number: 3,
        title: "Kingside counterattack (...Rg8 / ...g5 / ...h5)",
        summary: "When White clamps down tightly on ...d5 and ...b5, Black pivots unexpectedly to the kingside with ...Rg8 and ...g5. Pushing the g-pawn drives back White's defenders and creates sharp double-edged chances. Example: Niemann – Giri, 2022.",
        setup_fen: "r2qkb1r/1b1n1ppp/pp1pp3/8/2PQPP2/2N5/PP3P1P/R1B1RBK1 b kq - 0 13",
        search_preset: Some(StructurePreset::Hedgehog),
        presets: &[StructurePreset::Hedgehog],
        game_label: "Niemann – Giri, 2022",
        green_squares: &[Square::G5, Square::G8],
        gold_squares: &[Square::D6, Square::E6],
        arrows: &[(Square::H8, Square::G8), (Square::G7, Square::G5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Rg8", "Bg2", "Qh4", "Qd3", "g5"],
        fast_forward_plies: &[],
    },
    // --- SICILIAN ---
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::White,
        plan_number: 1,
        title: "Dominate d5 outpost (Nd5 / Bg5xf6)",
        summary: "A classic Sicilian theme plants a knight on d5 and removes its main defender with Bxf6. Eliminating the f6-knight cements lasting control over the central outpost and damages Black's piece coordination. Example: Nepomniachtchi – Carlsen, 2020.",
        setup_fen: "r1bqkb1r/1p3ppp/p1np1n2/1N2p1B1/4P3/2N5/PPP2PPP/R2QKB1R w KQkq - 0 8",
        search_preset: Some(StructurePreset::Boleslavsky),
        presets: &[StructurePreset::Boleslavsky, StructurePreset::NajdorfStructure],
        game_label: "Nepomniachtchi – Carlsen, 2020",
        green_squares: &[Square::D5],
        gold_squares: &[Square::D6, Square::E5],
        arrows: &[(Square::C3, Square::D5), (Square::G5, Square::F6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Na3", "b5", "Nd5", "Be7", "Bxf6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::White,
        plan_number: 2,
        title: "Kingside pawn storm (g4-g5 / h4-h5)",
        summary: "When kings sit on opposite wings, speed dictates everything: White drives h4-h5 and follows with hxg6 to shred Black's kingside shelter. Opening the h-file aims directly at the enemy king with major pieces. Example: Rodriguez Vila – Dominguez Perez, 2013.",
        setup_fen: "2b1k2r/2q2pbp/p2pp1p1/4n1P1/1p2PB1P/1P4Q1/P1P2P2/1NK2B1R w k - 0 20",
        search_preset: Some(StructurePreset::Dragon),
        presets: &[StructurePreset::Dragon, StructurePreset::Scheveningen, StructurePreset::NajdorfStructure],
        game_label: "Rodriguez Vila – Dominguez Perez, 2013",
        green_squares: &[Square::G5, Square::H5],
        gold_squares: &[Square::G4, Square::H4],
        arrows: &[(Square::H4, Square::H5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["h5", "O-O", "Qh3", "Rd8", "hxg6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::White,
        plan_number: 3,
        title: "Kingside break f2-f4-f5",
        summary: "Pushing f4-f5 seizes kingside space and clamps down on the light squares around Black's e6-pawn. Followed by g4, the advance supports a dangerous piece buildup without weakening White's own king. Example: Carlsen – Dominguez Perez, 2025.",
        setup_fen: "rn1qk2r/1p2bppp/p2pbn2/4p3/4PP2/1NN5/PPP1B1PP/R1BQK2R w KQkq - 1 9",
        search_preset: Some(StructurePreset::NajdorfE5VsF4),
        presets: &[StructurePreset::NajdorfE5VsF4],
        game_label: "Carlsen – Dominguez Perez, 2025",
        green_squares: &[Square::F5],
        gold_squares: &[Square::E4, Square::F4],
        arrows: &[(Square::F4, Square::F5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["f5", "Bd7", "g4", "Bc6", "Bf3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::White,
        plan_number: 4,
        title: "Queenside majority push (b4 / c5 / a4)",
        summary: "In structures where Black expands early on the queenside, White answers with a4 to challenge b5 and secure the c4/d5 squares. Controlling the a-file stops Black's counterplay before it gathers momentum. Example: Carlsen – Grischuk, 2015.",
        setup_fen: "rnbqk2r/4bppp/p2p1n2/1p2p3/4P3/2N3P1/PPP1NPBP/R1BQK2R w KQkq - 0 9",
        search_preset: Some(StructurePreset::NajdorfQueensideB5),
        presets: &[StructurePreset::NajdorfQueensideB5, StructurePreset::NajdorfStructure],
        game_label: "Carlsen – Grischuk, 2015",
        green_squares: &[Square::A4],
        gold_squares: &[Square::A6, Square::B5],
        arrows: &[(Square::A2, Square::A4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nd5", "Nbd7", "Nec3", "Bb7", "a4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::Black,
        plan_number: 1,
        title: "Central ...d6-d5 counterstrike",
        summary: "Black's ideal Sicilian equalizer is landing ...d6-d5 at a moment when White's center is stretched. Pushing d5 frees every minor piece at once and hands Black an active, balanced middlegame. Example: Vachier Lagrave – Salgado Lopez, 2016.",
        setup_fen: "r3kb1r/2q2pp1/p1bppn1p/1p6/4P3/4BP2/PPPQN1PP/1K1R1B1R b kq - 3 13",
        search_preset: Some(StructurePreset::Scheveningen),
        presets: &[StructurePreset::Scheveningen, StructurePreset::NajdorfStructure, StructurePreset::Boleslavsky],
        game_label: "Vachier Lagrave – Salgado Lopez, 2016",
        green_squares: &[Square::D5],
        gold_squares: &[Square::D6, Square::E4],
        arrows: &[(Square::C6, Square::B7), (Square::D6, Square::D5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Bb7", "Nd4", "e5", "Nb3", "d5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::Black,
        plan_number: 2,
        title: "Queenside ...b7-b5-b4 expansion",
        summary: "Driving the queenside majority forward with ...b5-b4 kicks White's knight away from c3 and disrupts the defense of e4. Gaining tempos on the queenside accelerates Black's counterattack along the open files. Example: Topalov – Kasparov, 1997.",
        setup_fen: "r1b1k2r/2q1bppp/p2ppn2/1p4P1/4PP2/1NN2Q2/PPP4P/2KR1B1R b kq - 0 13",
        search_preset: Some(StructurePreset::NajdorfQueensideB5),
        presets: &[StructurePreset::NajdorfQueensideB5, StructurePreset::Scheveningen],
        game_label: "Topalov – Kasparov, 1997",
        green_squares: &[Square::B4, Square::C3],
        gold_squares: &[Square::A6, Square::B5],
        arrows: &[(Square::B5, Square::B4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nd7", "a3", "Rb8", "h4", "b4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::Black,
        plan_number: 3,
        title: "Half-open c-file & ...Rc8 / ...Nc4 pressure",
        summary: "Classic Sicilian Dragon counterplay maneuvers the knight via a5 to c4 while bringing the rook to the half-open c-file. Planting a knight on c4 pressures b2 and creates nagging tactical headaches behind White's center. Example: Van Foreest – Andreikin, 2023.",
        setup_fen: "r2qk2r/pp1bppb1/2np1np1/7p/3NP3/1BN1BP2/PPPQ2PP/R3K2R b KQkq - 5 10",
        search_preset: Some(StructurePreset::Dragon),
        presets: &[StructurePreset::Dragon],
        game_label: "Van Foreest – Andreikin, 2023",
        green_squares: &[Square::C4, Square::C8],
        gold_squares: &[Square::B2, Square::C3],
        arrows: &[(Square::A8, Square::C8), (Square::A5, Square::C4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Na5", "O-O", "Rc8", "Rad1", "Nc4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::Black,
        plan_number: 4,
        title: "Kingside ...f7-f5 counterplay",
        summary: "In e5-based Sicilian lines, Black counters White's bind with ...f7-f5. Challenging the e4-pawn directly opens the f-file and activates the dark-squared bishop toward the center and kingside. Example: Leko – Gelfand, 2001.",
        setup_fen: "r4rk1/1bqn1ppp/p2p4/1p2p1P1/4PP2/P1N2Q2/1PPRB2P/2K4R b - - 1 16",
        search_preset: Some(StructurePreset::NajdorfE5VsF4),
        presets: &[StructurePreset::Boleslavsky, StructurePreset::NajdorfE5VsF4],
        game_label: "Leko – Gelfand, 2001",
        green_squares: &[Square::F5],
        gold_squares: &[Square::E4, Square::E5],
        arrows: &[(Square::F7, Square::F5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["f5", "gxf6", "Nxf6", "f5", "Rac8"],
        fast_forward_plies: &[],
    },
    // --- SLAV ---
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::White,
        plan_number: 1,
        title: "Ne5 outpost & kingside attack",
        summary: "Holding the half-open d4 center gives White a natural outpost on e5 for the knight alongside active diagonal pressure on h7. Combining Ne5 with Bd3 keeps Black's cramped position under heavy strain. Example: Anand – Carlsen, 2013.",
        setup_fen: "rn1qkbnr/pp3pp1/2p1p1bp/8/3P3P/5NN1/PPP2PP1/R1BQKB1R w KQkq - 0 8",
        search_preset: Some(StructurePreset::SlavCaroKann),
        presets: &[StructurePreset::SlavCaroKann],
        game_label: "Anand – Carlsen, 2013",
        green_squares: &[Square::E5, Square::H7],
        gold_squares: &[Square::D4],
        arrows: &[(Square::F3, Square::E5), (Square::F1, Square::D3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Ne5", "Bh7", "Bd3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::White,
        plan_number: 2,
        title: "Queenside c4-c5 clamp or minority push",
        summary: "Advancing c4-c5 clamps down on Black's queenside and stops the freeing ...c5 break dead in its tracks. The forward wedge locks in White's space edge and weakens Black's coordination around d6. Example: Andreikin – Aronian, 2022.",
        setup_fen: "r2q1r1k/pp3ppb/2p1p2p/n6P/3P1Q2/P1P3P1/P2N1PB1/2R2RK1 w - - 0 20",
        search_preset: Some(StructurePreset::SlavCaroKann),
        presets: &[StructurePreset::SlavCaroKann],
        game_label: "Andreikin – Aronian, 2022",
        green_squares: &[Square::C5],
        gold_squares: &[Square::C6, Square::D4],
        arrows: &[(Square::C4, Square::C5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Qe5", "b6", "c4", "Rc8", "c5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::White,
        plan_number: 3,
        title: "Central e4-e5 advance",
        summary: "In open Slav lines, driving e4-e5 gains central territory and restricts Black's pieces to passive squares. Securing the d6-outpost and shifting a knight to e4 builds lasting positional pressure. Example: So – Nakamura, 2018.",
        setup_fen: "rn1q1rk1/pp3pbp/2p1p1p1/3n4/3P4/2N1PB1P/PP3PP1/R1BQ1RK1 w - - 0 11",
        search_preset: Some(StructurePreset::SlavMainline),
        presets: &[StructurePreset::SlavMainline],
        game_label: "So – Nakamura, 2018",
        green_squares: &[Square::E5],
        gold_squares: &[Square::D4, Square::E4],
        arrows: &[(Square::E4, Square::E5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["e4", "Nb6", "e5", "N8d7", "Ne4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::Black,
        plan_number: 1,
        title: "Liberating ...c6-c5 central break",
        summary: "Black's chief equalizing strike in the Caro-Kann and Slav center is timing ...c6-c5 to challenge White's d4-pawn. Opening the center transforms the pawn skeleton and activates the queenside rook. Example: Ivanchuk – Karpov, 1991.",
        setup_fen: "r1bqkb1r/pp1n1ppp/2p1pn2/6N1/2BP4/8/PPP1QPPP/R1B1K1NR b KQkq - 1 7",
        search_preset: Some(StructurePreset::SlavCaroKann),
        presets: &[StructurePreset::SlavCaroKann],
        game_label: "Ivanchuk – Karpov, 1991",
        green_squares: &[Square::C5],
        gold_squares: &[Square::C6, Square::D4],
        arrows: &[(Square::C6, Square::C5)],
        hint_arrows: &[(Square::C5, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["Nb6", "Bd3", "h6", "N5f3", "c5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::Black,
        plan_number: 2,
        title: "Central ...e6-e5 counterbreak",
        summary: "When White delays preventing it, Black breaks free with ...e6-e5. Contesting the middle immediately clears diagonals for the bishops and dismantles White's central space edge. Example: Ivanchuk – Karjakin, 2011.",
        setup_fen: "r2qk2r/pp1nbppp/2p1pn2/5b2/2QP4/4PNP1/PP3PBP/RNB2RK1 b kq - 0 9",
        search_preset: Some(StructurePreset::SlavMainline),
        presets: &[StructurePreset::SlavMainline],
        game_label: "Ivanchuk – Karjakin, 2011",
        green_squares: &[Square::E5],
        gold_squares: &[Square::D4, Square::C6],
        arrows: &[(Square::E6, Square::E5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["O-O", "Qe2", "Qc7", "Nc3", "e5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::Black,
        plan_number: 3,
        title: "Queenside ...b5 & knight activity",
        summary: "Repositioning the knight to d5 alongside solid queenside play anchors Black's position against White's central pawns. Keeping d5 occupied blocks White's expansion while preparing active flank play. Example: Vachier Lagrave – Carlsen, 2019.",
        setup_fen: "r1b1kb1r/pp1npp1p/2pq1np1/8/2NP4/2N4P/PPP2PP1/R1BQKB1R b KQkq - 3 8",
        search_preset: Some(StructurePreset::SlavCaroKann),
        presets: &[StructurePreset::SlavCaroKann],
        game_label: "Vachier Lagrave – Carlsen, 2019",
        green_squares: &[Square::B5],
        gold_squares: &[Square::C6, Square::D4],
        arrows: &[(Square::B7, Square::B5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Qc7", "Be2", "Bg7", "O-O", "b5"],
        fast_forward_plies: &[],
    },
    // --- SEMISLAV ---
    StructurePlan {
        family: StructureFamily::SemiSlav,
        side: Color::White,
        plan_number: 1,
        title: "Central e3-e4 push",
        summary: "Building behind the solid Semi-Slav triangle, White pushes e3-e4 to claim central space and open paths for both bishops. Even if Black answers ...dxc4, recapturing with the bishop yields lively attacking play. Example: Ponomariov – Aronian, 2009.",
        setup_fen: "rnbqkb1r/1p3ppp/p1p1p3/3p4/2PP4/2N1PN2/PP1Q1PPP/R3KB1R w KQkq - 0 8",
        search_preset: Some(StructurePreset::SlavFormation),
        presets: &[StructurePreset::SlavFormation, StructurePreset::SemiSlavMeran],
        game_label: "Ponomariov – Aronian, 2009",
        green_squares: &[Square::E4],
        gold_squares: &[Square::D4, Square::E3],
        arrows: &[(Square::E3, Square::E4), (Square::C4, Square::D3)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["e4", "dxc4", "Bxc4", "b5", "Bd3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::SemiSlav,
        side: Color::White,
        plan_number: 2,
        title: "Central breakthrough (e4-e5 / d4-d5)",
        summary: "Once the center is mobilized with pawns on d4 and e4, White pushes e4-e5 to drive back Black's knight from f6. Claiming space on the kingside prepares a coordinated outpost transfer to e4. Example: Carlsen – Ding, 2020.",
        setup_fen: "r3kb1r/1b1n1p2/pqp1pn1p/1p4p1/P1pPP3/2N3B1/1P1NBPPP/R2Q1RK1 w kq - 0 13",
        search_preset: Some(StructurePreset::SemiSlavMeran),
        presets: &[StructurePreset::SemiSlavMeran],
        game_label: "Carlsen – Ding, 2020",
        green_squares: &[Square::E5],
        gold_squares: &[Square::D4, Square::E4],
        arrows: &[(Square::E4, Square::E5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["e5", "Nd5", "Nde4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::SemiSlav,
        side: Color::Black,
        plan_number: 1,
        title: "Meran queenside expansion (...b5 & ...Bb7)",
        summary: "The hallmark of the Meran is seizing queenside territory with ...b5-b4 and fianchettoing the bishop to b7. Expanding rapidly challenges White's knight and aims strong pressure down the long diagonal. Example: Vidit – Carlsen, 2023.",
        setup_fen: "rnbqkb1r/2p2ppp/p3pn2/1p6/3P4/4PN2/PP2BPPP/RNBQ1RK1 b kq - 1 7",
        search_preset: Some(StructurePreset::SemiSlavMeran),
        presets: &[StructurePreset::SemiSlavMeran],
        game_label: "Vidit – Carlsen, 2023",
        green_squares: &[Square::B5, Square::B7],
        gold_squares: &[Square::A6, Square::E6],
        arrows: &[(Square::C8, Square::B7), (Square::B5, Square::B4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Bb7", "a4", "b4", "a5", "Nbd7"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::SemiSlav,
        side: Color::Black,
        plan_number: 2,
        title: "Central ...c6-c5 or ...e6-e5 liberation",
        summary: "Capturing ...dxc4 opens the center, allowing Black to expand with ...b5 and follow directly with the liberating ...c5 strike. Active queenside play dismantles White's center before a kingside attack can form. Example: Mamedyarov – Andreikin, 2014.",
        setup_fen: "r1bqkb1r/1p1n1ppp/p1p1pn2/3p4/2PP4/P1N1PN2/1PQ2PPP/R1B1KB1R b KQkq - 0 7",
        search_preset: Some(StructurePreset::SlavFormation),
        presets: &[StructurePreset::SlavFormation, StructurePreset::SemiSlavMeran],
        game_label: "Mamedyarov – Andreikin, 2014",
        green_squares: &[Square::C5],
        gold_squares: &[Square::D5, Square::D4],
        arrows: &[(Square::C6, Square::C5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["dxc4", "Bxc4", "b5", "Ba2", "c5"],
        fast_forward_plies: &[],
    },
    // --- GRUNFELD ---
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::White,
        plan_number: 1,
        title: "Central advance d4-d5 passed pawn",
        summary: "Holding the classic Grünfeld center with c3, d4, and e4, White drives d4-d5 as soon as Black's pressure allows, carving out a protected passed pawn and seizing central space. Even when Black counterpunches on the wing, the advanced d-pawn dictates piece coordination. Example: Sivuk – Mishra, 2026.",
        setup_fen: "rn3rk1/pp2ppbp/6p1/q1p5/3PP1b1/2P1BN2/P2Q1PPP/2R1KB1R w K - 6 11",
        search_preset: Some(StructurePreset::GrunfeldCenter),
        presets: &[StructurePreset::GrunfeldCenter, StructurePreset::GrunfeldD5PassedPawn],
        game_label: "Sivuk – Mishra, 2026",
        green_squares: &[Square::D5, Square::C5],
        gold_squares: &[Square::D4, Square::E4],
        arrows: &[(Square::D4, Square::D5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["d5", "b5", "Bxc5", "Bxf3", "gxf3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::White,
        plan_number: 2,
        title: "Kingside attack (e4-e5 / h4-h5)",
        summary: "When the d-pawn passes into the fifth rank, pushing e4-e5 drives Black's pieces back and supports an even deeper advance to d6. White turns central space straight into concrete tactical threats. Example: Mamedyarov – Carlsen, 2018.",
        setup_fen: "r2r2k1/1pqbppbp/6p1/3P4/p1N1P3/P2Q2P1/5PBP/2R2RK1 w - - 1 21",
        search_preset: Some(StructurePreset::GrunfeldD5PassedPawn),
        presets: &[StructurePreset::GrunfeldD5PassedPawn],
        game_label: "Mamedyarov – Carlsen, 2018",
        green_squares: &[Square::E5],
        gold_squares: &[Square::D4, Square::G6],
        arrows: &[(Square::E4, Square::E5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Qe3", "Ra6", "e5", "b5", "d6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::White,
        plan_number: 3,
        title: "Control the open c-file (Rc1 & d5)",
        summary: "In the Grünfeld Exchange, control of the open c-file often decides the battle. Seizing the file with Rc1 secures infiltration squares like c6 and clamps down on Black's counterplay while preparing the central passed-pawn push d4-d5 and eventual rook invasion. Example: Karpov – Kasparov, 1990.",
        setup_fen: "2q1r1k1/4ppbp/p5p1/np4B1/3PP3/3Q1N1P/P4PP1/3R2K1 w - - 1 22",
        search_preset: Some(StructurePreset::GrunfeldD5PassedPawn),
        presets: &[StructurePreset::GrunfeldD5PassedPawn],
        game_label: "Karpov – Kasparov, 1990",
        green_squares: &[Square::C1, Square::C6, Square::D5],
        gold_squares: &[Square::D4],
        arrows: &[(Square::D1, Square::C1), (Square::D4, Square::D5), (Square::C1, Square::C6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Rc1", "Qb7", "d5", "Nc4", "Nd2", "Nxd2", "Bxd2", "Rc8", "Rc6"],
        fast_forward_plies: &[3, 4, 5, 6],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::Black,
        plan_number: 1,
        title: "Undermine the center with ...c7-c5",
        summary: "Black immediately attacks White's broad center with ...c7-c5, follows with ...Nc6, and captures ...cxd4 to unleash the g7-bishop along the long diagonal. Swinging the queen to a5 turns the open lines into concrete tactical pressure. Example: Sjugirov – Stribuk, 2026.",
        setup_fen: "rnbq1rk1/ppp1ppbp/6p1/8/3PP3/2P2N1P/P4PP1/R1BQKB1R b KQ - 0 8",
        search_preset: Some(StructurePreset::GrunfeldCenter),
        presets: &[StructurePreset::GrunfeldCenter],
        game_label: "Sjugirov – Stribuk, 2026",
        green_squares: &[Square::C5, Square::D4],
        gold_squares: &[Square::G7, Square::C6],
        arrows: &[(Square::C7, Square::C5), (Square::B8, Square::C6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["c5", "Be2", "Nc6", "Be3", "cxd4", "cxd4", "Qa5+"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::Black,
        plan_number: 2,
        title: "Advance 2-vs-1 queenside majority",
        summary: "Black's enduring strategic trump in the Grünfeld is the 2-vs-1 queenside majority. Rolling ...b5, ...a5, and ...b4 forward threatens to create a dangerous outside passed pawn, forcing White to answer concretely in the center or on the kingside. Example: Sevian – Swiercz, 2025.",
        setup_fen: "2r1r1k1/pp1q1pbp/4p1p1/3nP1B1/3P4/1Q1R1B1P/P4PP1/5RK1 b - - 1 20",
        search_preset: Some(StructurePreset::GrunfeldQueensideMajority),
        presets: &[StructurePreset::GrunfeldQueensideMajority],
        game_label: "Sevian – Swiercz, 2025",
        green_squares: &[Square::B5, Square::B4],
        gold_squares: &[Square::A5],
        arrows: &[(Square::B7, Square::B5), (Square::A7, Square::A5), (Square::B5, Square::B4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["b5", "h4", "a5", "h5", "b4", "Re1"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::Black,
        plan_number: 3,
        title: "Diagonal & central piece pressure",
        summary: "Pairing ...Bg4 with ...Qa5 pins and probes the knights shielding White's d4- and c3-pawns. Combining active minor-piece pressure along the long diagonal with quick castling keeps White's center under constant scrutiny. Example: Gukesh – Firouzja, 2024.",
        setup_fen: "rnbqk2r/pp2ppbp/6p1/2p5/3PP3/2P1BN2/P4PPP/R2QKB1R b KQkq - 1 8",
        search_preset: Some(StructurePreset::GrunfeldCenter),
        presets: &[StructurePreset::GrunfeldCenter],
        game_label: "Gukesh – Firouzja, 2024",
        green_squares: &[Square::D4, Square::G4],
        gold_squares: &[Square::G7, Square::A5],
        arrows: &[(Square::C8, Square::G4), (Square::D8, Square::A5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Bg4", "Rc1", "O-O", "Be2", "Qa5", "Qd2"],
        fast_forward_plies: &[],
    },
    // --- BOTVINNIK ---
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::White,
        plan_number: 1,
        title: "Kingside break f2-f4-f5",
        summary: "Behind the signature c4-d3-e4 pawn triangle and kingside fianchetto, White prepares f2-f4 to expand against Black's king. Pushing f4 sets up an eventual f5 strike that cracks open the e- and f-files. Example: Aronian – Nepomniachtchi, 2016.",
        setup_fen: "r1bq1rk1/1p2ppbp/p1np1np1/2p5/2P1P3/2NP2P1/PP2NPBP/R1BQ1RK1 w - - 0 9",
        search_preset: Some(StructurePreset::Botvinnik),
        presets: &[StructurePreset::Botvinnik, StructurePreset::BotvinnikTriangle],
        game_label: "Aronian – Nepomniachtchi, 2016",
        green_squares: &[Square::F5],
        gold_squares: &[Square::C4, Square::D3, Square::E4],
        arrows: &[(Square::F2, Square::F4)],
        hint_arrows: &[(Square::F4, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["h3", "Rb8", "a4", "Nd7", "f4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::White,
        plan_number: 2,
        title: "Occupy the d5 outpost (Nc3-d5)",
        summary: "Controlling the center with e4 and c4 leaves the d5-square ripe for a knight invasion. Occupying d5 cements White's positional bind and forces Black to either tolerate the monster knight or reshape the pawns. Example: Vachier Lagrave – Mamedov, 2016.",
        setup_fen: "r1bqk2r/1pp1npbp/p1np2p1/4p3/2P1P3/2NP2P1/PP2NPBP/R1BQK2R w KQkq - 0 8",
        search_preset: Some(StructurePreset::Botvinnik),
        presets: &[StructurePreset::Botvinnik, StructurePreset::BotvinnikTriangle],
        game_label: "Vachier Lagrave – Mamedov, 2016",
        green_squares: &[Square::D5],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::C3, Square::D5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["h4", "h6", "Nd5", "b5", "O-O"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::White,
        plan_number: 3,
        title: "Queenside expansion (Rb1 + b2-b4)",
        summary: "Supporting b2-b4 with a3 and Rb1 opens an alternative attacking front on the queenside. Expanding on the wing stretches Black's defense while keeping White's central triangle completely intact. Example: So – Mamedyarov, 2021.",
        setup_fen: "r1bq1rk1/pp3pbp/2np1np1/2p1p3/2P1P3/2NP2P1/PP2NPBP/R1BQ1RK1 w - - 0 9",
        search_preset: Some(StructurePreset::BotvinnikTriangle),
        presets: &[StructurePreset::Botvinnik, StructurePreset::BotvinnikTriangle],
        game_label: "So – Mamedyarov, 2021",
        green_squares: &[Square::B4],
        gold_squares: &[Square::B1, Square::C4],
        arrows: &[(Square::A1, Square::B1), (Square::B2, Square::B4)],
        hint_arrows: &[(Square::B4, Square::B5)],
        animated_maneuver: None,
        animated_moves: &["a3", "a6", "Rb1", "Rb8", "b4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::Black,
        plan_number: 1,
        title: "Central ...d6-d5 or ...f7-f5 strike",
        summary: "Against the solid Botvinnik setup, Black generates direct counterplay with ...f7-f5. Challenging White's e4-point keeps the position fluid and gives Black active play along the kingside files. Example: Ivanchuk – Giri, 2017.",
        setup_fen: "r1bqk1nr/pp3pbp/2np2p1/2p1p3/2P1P3/2NP2P1/PP2NPBP/R1BQK2R b KQkq - 3 7",
        search_preset: Some(StructurePreset::Botvinnik),
        presets: &[StructurePreset::Botvinnik, StructurePreset::BotvinnikTriangle],
        game_label: "Ivanchuk – Giri, 2017",
        green_squares: &[Square::F5],
        gold_squares: &[Square::E4, Square::C4],
        arrows: &[(Square::F7, Square::F5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nge7", "O-O", "O-O", "f4", "f5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::Black,
        plan_number: 2,
        title: "Queenside ...b7-b5 counterplay",
        summary: "Pushing ...b7-b5 backed by ...Rb8 strikes directly at White's c4-pawn. Undermining the base of the central triangle relieves the spatial squeeze and activates Black's queenside pieces. Example: Wang – Aronian, 2013.",
        setup_fen: "r1bq1rk1/pp2ppbp/2np1np1/2p5/2P1P3/2NP2P1/PP2NPBP/R1BQ1RK1 b - - 0 8",
        search_preset: Some(StructurePreset::BotvinnikTriangle),
        presets: &[StructurePreset::Botvinnik, StructurePreset::BotvinnikTriangle],
        game_label: "Wang – Aronian, 2013",
        green_squares: &[Square::B5],
        gold_squares: &[Square::C4],
        arrows: &[(Square::A8, Square::B8), (Square::B7, Square::B5)],
        hint_arrows: &[(Square::B5, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["Rb8", "h3", "a6", "Be3", "b5"],
        fast_forward_plies: &[],
    },
    // --- FRENCH ---
    StructurePlan {
        family: StructureFamily::French,
        side: Color::White,
        plan_number: 1,
        title: "Kingside chain attack (f4-f5 & fxe6)",
        summary: "In the locked French pawn chain, White storms the kingside directly with f4-f5 to tear open the e6-base. Capturing fxe6 pries open lines against Black's uncastled king and converts the spatial advantage into a concrete mating attack. Example: Svidler – Van Foreest, 2026.",
        setup_fen: "r2qk2r/1p1nbp2/2n1p1pp/2ppP3/p2P1PP1/2PQ1N2/PPN4P/R1B2RK1 w kq - 1 16",
        search_preset: Some(StructurePreset::FrenchChain),
        presets: &[StructurePreset::FrenchChain, StructurePreset::FrenchWinawerC4],
        game_label: "Svidler – Van Foreest, 2026",
        green_squares: &[Square::F5, Square::E6],
        gold_squares: &[Square::D4, Square::E5, Square::F4],
        arrows: &[(Square::F4, Square::F5), (Square::F5, Square::E6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["f5", "gxf5", "gxf5", "Qb6", "fxe6", "Rg8+", "Kh1"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::White,
        plan_number: 2,
        title: "Dominate e5 outpost & kingside attack",
        summary: "When White controls e5 securely, placing a knight there and swinging the queen to g4 piles overwhelming pressure onto g7 and h7. The combination of central dominance and piece attack defines the French middlegame. Example: Kasparov – Ponomariov, 2002.",
        setup_fen: "r1bqkb1r/pp3ppp/4pn2/2p5/3P4/2P2N2/PP3PPP/R1BQKB1R w KQkq - 0 8",
        search_preset: Some(StructurePreset::FrenchTarraschDxE),
        presets: &[StructurePreset::FrenchTarraschDxE],
        game_label: "Kasparov – Ponomariov, 2002",
        green_squares: &[Square::G4, Square::E5, Square::H7],
        gold_squares: &[Square::D4],
        arrows: &[(Square::F3, Square::E5), (Square::D1, Square::G4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Ne5", "Nd7", "Bb5", "Bd6", "Qg4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::White,
        plan_number: 3,
        title: "Stabilize d4 & queenside expansion",
        summary: "Against relentless pressure on d4, White secures the queenside with a3 and expands with b4 to claim space and push back Black's pieces. Stabilizing the flank neutralizes Black's counterplay. Example: Vachier Lagrave – Aronian, 2024.",
        setup_fen: "r1bqk2r/pp1nbppp/2n1p3/2ppP3/3P4/2P2N2/PP2NPPP/R1BQKB1R w KQkq - 3 8",
        search_preset: Some(StructurePreset::FrenchWinawerC4),
        presets: &[StructurePreset::FrenchWinawerC4],
        game_label: "Vachier Lagrave – Aronian, 2024",
        green_squares: &[Square::B4, Square::D4],
        gold_squares: &[Square::C3, Square::A3],
        arrows: &[(Square::A2, Square::A3), (Square::B2, Square::B4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["h4", "Qa5", "a3", "cxd4", "b4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::Black,
        plan_number: 1,
        title: "Undermine d4 base (...c5, ...Nc6, ...Qb6)",
        summary: "Black's cleanest textbook counterplay in the French aims straight at the d4-base of White's pawn chain. After ...c5, developing ...Nc6 and swinging ...Qb6 out immediately loads pressure onto d4 and b2 while keeping the kingside calm. Example: Demchenko – Lazavik, 2026.",
        setup_fen: "rn1qkbnr/pp3ppp/4p3/2ppP3/3P4/2PQ4/PP2NPPP/RNB1K2R b KQkq - 1 7",
        search_preset: Some(StructurePreset::FrenchWinawerC4),
        presets: &[StructurePreset::FrenchChain, StructurePreset::FrenchWinawerC4],
        game_label: "Demchenko – Lazavik, 2026",
        green_squares: &[Square::D4, Square::B6],
        gold_squares: &[Square::C5, Square::C6],
        arrows: &[(Square::B8, Square::C6), (Square::D8, Square::B6)],
        hint_arrows: &[(Square::B6, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["Nc6", "O-O", "Qb6", "a3", "a5", "Nd2"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::Black,
        plan_number: 2,
        title: "Strike the e5 head with ...f7-f6",
        summary: "Striking the advanced e5-head with ...f7-f6 undermines White's entire spatial wedge. Opening the f-file activates Black's rook and clears central squares for counterplay. Example: Caruana – Kramnik, 2024.",
        setup_fen: "r1bqkb1r/pp1n1ppp/2n1p3/2ppP3/3P1P2/2P5/PP2N1PP/R1BQKBNR b KQkq - 0 7",
        search_preset: Some(StructurePreset::FrenchChain),
        presets: &[StructurePreset::FrenchChain, StructurePreset::FrenchWinawerC4],
        game_label: "Caruana – Kramnik, 2024",
        green_squares: &[Square::F6, Square::E5],
        gold_squares: &[Square::D5, Square::E6],
        arrows: &[(Square::F7, Square::F6)],
        hint_arrows: &[(Square::F6, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["Be7", "Nf3", "O-O", "a3", "f6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::Black,
        plan_number: 3,
        title: "Activate/trade the light-squared bishop",
        summary: "Solving the problem light-squared bishop transforms Black's French position: playing ...b6 and ...Ba6 contests the a6-f1 diagonal and aims to trade the cramped bishop for White's strong counterpart. Example: Grischuk – Popov, 2019.",
        setup_fen: "r1bq1rk1/pp2bppp/2n1pn2/2p5/3P4/2P2N2/PPB1NPPP/R1BQ1RK1 b - - 0 11",
        search_preset: Some(StructurePreset::FrenchTarraschDxE),
        presets: &[StructurePreset::FrenchTarraschDxE],
        game_label: "Grischuk – Popov, 2019",
        green_squares: &[Square::A6, Square::H5],
        gold_squares: &[Square::D5, Square::E6],
        arrows: &[(Square::B7, Square::B6), (Square::C8, Square::A6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["b6", "Bg5", "Ba6", "Re1", "h6"],
        fast_forward_plies: &[],
    },
    // --- KINGSINDIAN ---
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::White,
        plan_number: 1,
        title: "Queenside chain attack (c4-c5)",
        summary: "In the classic closed chain battle, White attacks the d6-base directly with c4-c5 and follows with cxd6. Opening the c-file creates concrete queenside targets and keeps Black racing against the clock on the opposite wing. Example: Caruana – So, 2021.",
        setup_fen: "rnbqk2r/1pp1npb1/3p2pp/p2Pp3/2P1P2P/2NBBN2/PP3PP1/R2Q1RK1 w - - 0 11",
        search_preset: Some(StructurePreset::KingsIndianChain),
        presets: &[StructurePreset::KingsIndianChain],
        game_label: "Caruana – So, 2021",
        green_squares: &[Square::C5, Square::D6],
        gold_squares: &[Square::C4, Square::D5],
        arrows: &[(Square::C4, Square::C5), (Square::C5, Square::D6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["c5", "f5", "cxd6"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::White,
        plan_number: 2,
        title: "Queenside steamroller (b2-b4 & c4-c5)",
        summary: "Pairing b2-b4 with c4-c5 builds a relentless queenside steamroller aimed at breaking through on the c-file. Advancing on the wing maximizes White's space edge before Black's kingside attack matures. Example: Anand – Caruana, 2021.",
        setup_fen: "r2qr1k1/1ppbnpb1/p2p1npp/3Pp3/2P1P3/5N1P/PPB2PP1/RNBQR1K1 w - - 0 13",
        search_preset: Some(StructurePreset::KingsIndianChain),
        presets: &[StructurePreset::KingsIndianChain],
        game_label: "Anand – Caruana, 2021",
        green_squares: &[Square::B4, Square::C5],
        gold_squares: &[Square::D5, Square::E4],
        arrows: &[(Square::B2, Square::B4), (Square::C4, Square::C5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nc3", "Nh7", "b4", "f5", "c5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::White,
        plan_number: 3,
        title: "Open d-file & central/kingside bind",
        summary: "In exchanged King's Indian centers, White relies on central control around d5 and active rooks on the open d-file. Pairing Nd5 with Rfd1 clamps down on Black's counterplay across both wings. Example: Nakamura – Carlsen, 2024.",
        setup_fen: "r4rk1/pbp1qpbp/1p3np1/4p3/2P1P3/1PN5/PBQ1BPPP/R4RK1 w - - 0 14",
        search_preset: Some(StructurePreset::KingsIndianExchange),
        presets: &[StructurePreset::KingsIndianExchange],
        game_label: "Nakamura – Carlsen, 2024",
        green_squares: &[Square::D5, Square::F4],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::C3, Square::D5), (Square::F1, Square::D1)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nd5", "Qd6", "Rfd1", "c5", "a4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::Black,
        plan_number: 1,
        title: "Kingside pawn storm (...f5-f4 & ...g5)",
        summary: "Once the center locks, Black launches the trademark kingside storm with ...f5-f4 and ...g5. Driving pawns toward White's king threatens ...g4 and creates lasting attacking space for piece transfers. Example: Martirosyan – Carlsen, 2025.",
        setup_fen: "r1bq1rk1/1ppnnpb1/3p2pp/p2Pp3/2P1P3/P1NBBN2/1P3PPP/R2QR1K1 b - - 0 12",
        search_preset: Some(StructurePreset::KingsIndianChain),
        presets: &[StructurePreset::KingsIndianChain],
        game_label: "Martirosyan – Carlsen, 2025",
        green_squares: &[Square::F4, Square::G5],
        gold_squares: &[Square::E5, Square::D6],
        arrows: &[(Square::F7, Square::F5), (Square::F5, Square::F4), (Square::G6, Square::G5)],
        hint_arrows: &[(Square::G5, Square::G4)],
        animated_maneuver: None,
        animated_moves: &["f5", "b4", "f4", "Bd2", "g5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::Black,
        plan_number: 2,
        title: "Open f-file (...f5xe4 & kingside play)",
        summary: "Capturing ...f5xe4 opens the f-file and frees Black's pieces for active kingside play instead of keeping the center locked. Following up with ...Bg4 and ...Bf8 clears the diagonal and challenges White's dark-squared bishop while contesting e4. Example: Bok – Liang, 2025.",
        setup_fen: "r1b1r1k1/pp4bp/n1p2np1/4pp2/2P1P3/BPN2NP1/P4PBP/3RR1K1 b - - 2 13",
        search_preset: Some(StructurePreset::KingsIndianExchange),
        presets: &[StructurePreset::KingsIndianExchange],
        game_label: "Bok – Liang, 2025",
        green_squares: &[Square::E4, Square::G4],
        gold_squares: &[Square::F8, Square::G7],
        arrows: &[(Square::F5, Square::E4), (Square::C8, Square::G4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["fxe4", "Ng5", "Bg4", "Rb1", "Bf8", "Bxf8", "Kxf8", "Ncxe4", "Nxe4"],
        fast_forward_plies: &[3, 5, 6],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::Black,
        plan_number: 3,
        title: "Central/queenside counterplay (...c6 / ...Nc5)",
        summary: "When White pushes aggressively on the queenside, Black contests the flank with ...a5 and ...Nxc5. Securing the c5-outpost halts White's steamroller and keeps Black's pieces actively coordinated. Example: Andreikin – Sjugirov, 2016.",
        setup_fen: "r1bqrbk1/pp1n1p1p/3p1np1/2pPp3/1PP1P3/P1NB1N1P/5PP1/R1BQ1RK1 b - - 0 14",
        search_preset: Some(StructurePreset::KingsIndianC5Chain),
        presets: &[StructurePreset::KingsIndianC5Chain],
        game_label: "Andreikin – Sjugirov, 2016",
        green_squares: &[Square::C5, Square::C6],
        gold_squares: &[Square::D6, Square::E5],
        arrows: &[(Square::A7, Square::A5), (Square::D7, Square::C5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Nh5", "Re1", "a5", "bxc5", "Nxc5"],
        fast_forward_plies: &[],
    },
    // --- BENONI ---
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::White,
        plan_number: 1,
        title: "Central breakthrough (e4-e5 & d5-d6)",
        summary: "The trademark Benoni breakthrough fires e4-e5 to open the center immediately. After ...dxe5 Bxe5, White pivots toward a dynamic passed pawn push with d5-d6—even sacrificing the pawn when it paralyzes Black's coordination and unleashes the bishops. Example: Xu – Zhu, 2026.",
        setup_fen: "2b1rrk1/1p2qpbp/p2p1np1/2pP4/4PB2/2N2B1P/PP1Q1PP1/2R1R1K1 w - - 1 18",
        search_preset: Some(StructurePreset::BenoniStructure),
        presets: &[StructurePreset::BenoniStructure],
        game_label: "Xu – Zhu, 2026",
        green_squares: &[Square::E5, Square::D6],
        gold_squares: &[Square::D5, Square::E4],
        arrows: &[(Square::E4, Square::E5), (Square::D5, Square::D6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["e5", "dxe5", "Bxe5", "Qd8", "a4", "b6", "d6"],
        fast_forward_plies: &[3, 4, 5],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::White,
        plan_number: 2,
        title: "Queenside clamp a4 & Nc4 targeting d6",
        summary: "Clamping down on ...b5 with a2-a4 stops Black's queenside counterplay before repositioning the knight to c4. From c4 the knight hammers the backward d6-pawn and ties down Black's defenders. Example: Caruana – Grischuk, 2018.",
        setup_fen: "r1bqr1k1/ppn2pbp/3p1np1/2pP4/4P3/2N5/PP1NBPPP/R1BQ1RK1 w - - 1 12",
        search_preset: Some(StructurePreset::BenoniStructure),
        presets: &[StructurePreset::BenoniStructure],
        game_label: "Caruana – Grischuk, 2018",
        green_squares: &[Square::C4, Square::D6],
        gold_squares: &[Square::A4, Square::D5],
        arrows: &[(Square::A2, Square::A4), (Square::D2, Square::C4)],
        hint_arrows: &[(Square::C4, Square::D6)],
        animated_maneuver: None,
        animated_moves: &["a4", "Rb8", "f3", "a6", "a5", "Bd7", "Nc4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::White,
        plan_number: 3,
        title: "Kingside expansion f2-f4-f5",
        summary: "Against the closed Czech Benoni center, White shifts weight to the kingside by advancing f4 and f5. Cramping Black's dark squares creates long-term attacking chances against the castled king. Example: Ponomariov – Carlsen, 2008.",
        setup_fen: "1r3rk1/pbq2ppp/3p1b2/p1pPp3/2P1P1Q1/2P3P1/P2B1P1P/1R2RBK1 w - - 4 20",
        search_preset: Some(StructurePreset::CzechBenoni),
        presets: &[StructurePreset::CzechBenoni],
        game_label: "Ponomariov – Carlsen, 2008",
        green_squares: &[Square::F5],
        gold_squares: &[Square::D5, Square::E4, Square::F4],
        arrows: &[(Square::F2, Square::F4), (Square::F4, Square::F5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["f4", "Bc8", "f5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::White,
        plan_number: 4,
        title: "Counter-blockade b2-b4 vs ...b5+c4",
        summary: "When Black rolls the queenside pawns forward with ...b5 and ...c4, White can answer directly with b2-b4. Even though it hands Black a protected passer if left alone, b4 denies Black's knight the prized c5-square and pressures Black into dissolving the dangerous b5-c4 duo. Example: Maghsoodloo – Durarbayli, 2022.",
        setup_fen: "rq2r1k1/1b1n1pbp/p2p1np1/1ppP4/P3P3/1PN2NPP/2Q2PB1/R1B1R1K1 w - - 1 18",
        search_preset: Some(StructurePreset::BenoniStructure),
        presets: &[StructurePreset::BenoniStructure],
        game_label: "Maghsoodloo – Durarbayli, 2022",
        green_squares: &[Square::B4, Square::C5],
        gold_squares: &[Square::B5, Square::C4],
        arrows: &[(Square::B3, Square::B4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Bb2", "c4", "b4", "bxa4", "Rxa4"],
        fast_forward_plies: &[0],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::Black,
        plan_number: 1,
        title: "Queenside counterplay (...b5 & b-file pressure)",
        summary: "Even after White clamps down with a4-a5, Black often still launches ...b5! After axb6 ...Rxb6 (or ...Qxb6), open b-file activity offsets the backward a-pawn. In related Benoni races, landing ...Bb5 before committing pawns is another practical rule of thumb. Example: Lazavik – Zemlyanskii, 2026.",
        setup_fen: "1r1qr1k1/1pn2pbp/p2p1np1/P1pP2B1/2B1P3/2N2P2/1P4PP/R2Q1RK1 b - - 0 17",
        search_preset: Some(StructurePreset::BenoniStructure),
        presets: &[StructurePreset::BenoniStructure],
        game_label: "Lazavik – Zemlyanskii, 2026",
        green_squares: &[Square::B5, Square::B6],
        gold_squares: &[Square::A5, Square::B8],
        arrows: &[(Square::B7, Square::B5), (Square::B8, Square::B6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["b5", "axb6", "Rxb6", "f4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::Black,
        plan_number: 2,
        title: "Benko a/b-file pressure (...Ba6, ...Rb8)",
        summary: "Compensating for the sacrificed pawn in the Benko, Black floods the open a- and b-files with rooks and queen pressure. Coordinating ...Rfb8 and ...Qb6 ties White's queenside pieces into defensive knots. Example: Caruana – Grischuk, 2014.",
        setup_fen: "r1bq1rk1/4ppbp/n2p1np1/2pP4/8/2N2NP1/PP2PPBP/R1BQ1RK1 b - - 1 10",
        search_preset: Some(StructurePreset::BenkoGambit),
        presets: &[StructurePreset::BenkoGambit],
        game_label: "Caruana – Grischuk, 2014",
        green_squares: &[Square::A2, Square::B2],
        gold_squares: &[Square::A6, Square::B8],
        arrows: &[(Square::D8, Square::B6), (Square::F8, Square::B8)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Bf5", "Ne1", "Qb6", "Nc2", "Rfb8"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::Black,
        plan_number: 3,
        title: "Kingside ...f5 counterbreak & e-file play",
        summary: "In locked Benoni structures, Black breaks out on the kingside with ...f7-f5 after regrouping the knights. Striking e4 challenges White's spatial advantage and opens dynamic counterplay. Example: Vidit – Abdusattorov, 2022.",
        setup_fen: "r1bq1rk1/pp3ppp/2np1n2/2pPp3/2P1P3/2PB1N2/P4PPP/R1BQ1RK1 b - - 0 10",
        search_preset: Some(StructurePreset::CzechBenoni),
        presets: &[StructurePreset::CzechBenoni],
        game_label: "Vidit – Abdusattorov, 2022",
        green_squares: &[Square::F5, Square::E4],
        gold_squares: &[Square::E5, Square::D6],
        arrows: &[(Square::F7, Square::F5)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Ne7", "Nd2", "Ne8", "Qe2", "f5"],
        fast_forward_plies: &[],
    },
    // --- NIMZODOUBLEDC ---
    StructurePlan {
        family: StructureFamily::NimzoDoubledC,
        side: Color::White,
        plan_number: 1,
        title: "Central & kingside expansion (e4 & f4-f5)",
        summary: "Holding the bishop pair despite the doubled c-pawns, White expands in the center with e4 and launches f2-f4. Trading the structural weakness for active space keeps sharp attacking chances alive. Example: Wang – So, 2022.",
        setup_fen: "r1bq1rk1/pp1p1ppp/2n1pn2/2p5/2PP4/P1PBP3/5PPP/R1BQK1NR w KQ - 2 8",
        search_preset: Some(StructurePreset::NimzoDoubledCPawns),
        presets: &[StructurePreset::NimzoDoubledCPawns],
        game_label: "Wang – So, 2022",
        green_squares: &[Square::E4, Square::F4],
        gold_squares: &[Square::C3, Square::C4],
        arrows: &[(Square::E3, Square::E4), (Square::F2, Square::F4)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Ne2", "b6", "O-O", "Ba6", "e4", "Ne8", "f4"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::NimzoDoubledC,
        side: Color::White,
        plan_number: 2,
        title: "Activate dark-squared bishop (Ba3 vs c5)",
        summary: "Developing the dark-squared bishop to a3 puts piercing pressure directly onto Black's c5-pawn. Activating the bishop pair along the open diagonals keeps White's positional trump screaming. Example: Mamedyarov – Yu, 2017.",
        setup_fen: "rnb2rk1/ppq2ppp/4pn2/2pp4/2PP4/P1P1PN2/2Q2PPP/R1B1KB1R w KQ - 1 9",
        search_preset: Some(StructurePreset::NimzoDoubledCPawns),
        presets: &[StructurePreset::NimzoDoubledCPawns],
        game_label: "Mamedyarov – Yu, 2017",
        green_squares: &[Square::A3, Square::C5],
        gold_squares: &[Square::C3, Square::C4],
        arrows: &[(Square::C1, Square::A3)],
        hint_arrows: &[(Square::A3, Square::C5)],
        animated_maneuver: None,
        animated_moves: &["a4", "Re8", "Ba3"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::NimzoDoubledC,
        side: Color::Black,
        plan_number: 1,
        title: "Blockade c4 (...c5, ...Na5 & ...Ba6)",
        summary: "The classic Nimzo blockade clamps down on the doubled c-pawns with ...Na5, ...Ba6, and ...c5. Converging pieces on the fixed c4-pawn forces White to defend passively. Example: Abdusattorov – Wei, 2025.",
        setup_fen: "r1bqk2r/p1pp1ppp/1pn1pn2/8/2PPP3/P1P2P2/6PP/R1BQKBNR b KQkq - 0 7",
        search_preset: Some(StructurePreset::NimzoDoubledCPawns),
        presets: &[StructurePreset::NimzoDoubledCPawns],
        game_label: "Abdusattorov – Wei, 2025",
        green_squares: &[Square::C4, Square::A6],
        gold_squares: &[Square::A5, Square::C5],
        arrows: &[(Square::C6, Square::A5), (Square::C8, Square::A6), (Square::C7, Square::C5)],
        hint_arrows: &[(Square::A6, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["Na5", "Bd3", "Ba6", "Qe2", "c5"],
        fast_forward_plies: &[],
    },
    StructurePlan {
        family: StructureFamily::NimzoDoubledC,
        side: Color::Black,
        plan_number: 2,
        title: "Target c4 with ...Qa5 & queenside pressure",
        summary: "Swinging the queen out to a5 targets both the c4- and c3-weaknesses while supporting ...b6. Sustained pressure on the doubled pawns ties White down to static defense. Example: Firouzja – Erigaisi, 2025.",
        setup_fen: "r1bqk2r/pp1n1ppp/4pn2/2pp4/2PP1B2/P1P1PN2/5PPP/R2QKB1R b KQkq - 0 8",
        search_preset: Some(StructurePreset::NimzoDoubledCPawns),
        presets: &[StructurePreset::NimzoDoubledCPawns],
        game_label: "Firouzja – Erigaisi, 2025",
        green_squares: &[Square::C4, Square::A5],
        gold_squares: &[Square::C3],
        arrows: &[(Square::D8, Square::A5), (Square::B7, Square::B6)],
        hint_arrows: &[],
        animated_maneuver: None,
        animated_moves: &["Qa5", "Qc2", "b6", "Nd2", "O-O"],
        fast_forward_plies: &[],
    },
];

/// Return all White or Black plans belonging to a [`StructureFamily`].
#[must_use]
pub fn plans_for_family(family: StructureFamily) -> Vec<&'static StructurePlan> {
    PLANS.iter().filter(|p| p.family == family).collect()
}

/// Return plans belonging to `family`, filtered to those matching `preset`
/// when a substructure chip is selected (falling back to all family plans if empty).
#[must_use]
pub fn plans_for_selection(
    family: StructureFamily,
    preset: Option<StructurePreset>,
) -> Vec<&'static StructurePlan> {
    match preset {
        Some(target) => {
            let filtered: Vec<&'static StructurePlan> = PLANS
                .iter()
                .filter(|p| p.family == family && p.presets.contains(&target))
                .collect();
            if filtered.is_empty() {
                plans_for_family(family)
            } else {
                filtered
            }
        }
        None => plans_for_family(family),
    }
}

/// Find a specific plan by its [`PlanId`].
#[must_use]
pub fn find_plan(id: PlanId) -> Option<&'static StructurePlan> {
    PLANS.iter().find(|p| p.id() == id)
}

/// Compile a [`StructurePlan`] into a chronological [`PlanSearchSpec`].
#[must_use]
pub fn plan_search_spec(plan: &StructurePlan) -> PlanSearchSpec {
    let base_structure = match plan.search_preset {
        // `StonewallBd2e1h4` already encodes the post-transfer bishop square; use
        // `StonewallAny` as the base structure so games enter Stonewall first and
        // then verify the `Bc1 -> Bd2 -> Be1 -> Bh4` waypoints chronologically.
        Some(StructurePreset::StonewallBd2e1h4) => Some(StructurePreset::StonewallAny),
        other => other,
    };

    let mut stages: Vec<Vec<AtomPredicate>> = Vec::new();
    if let Some(m) = plan.animated_maneuver {
        let waypoints = if m.waypoints.len() >= 3 {
            &m.waypoints[1..]
        } else {
            m.waypoints
        };
        for &sq in waypoints {
            stages.push(vec![AtomPredicate::HasPiece(sq, m.piece)]);
        }
    } else if !plan.animated_moves.is_empty()
        && let Ok(fen) = plan.setup_fen.parse::<Fen>()
        && let Ok(mut cur) = fen.into_position(crate::chess::CastlingMode::Standard)
    {
        let mut cleared_enemy_squares: Vec<(Square, Piece)> = Vec::new();
        for (ply_idx, san_str) in plan.animated_moves.iter().enumerate() {
            let mover_color = cur.turn();
            let Ok(mv) = San::Raw((*san_str).to_string()).to_move(&cur) else {
                continue;
            };
            let captured = cur
                .board()
                .piece_at(mv.to())
                .filter(|p| p.color != mover_color);
            cur = cur.play_unchecked(mv);
            if mover_color == plan.side && !plan.fast_forward_plies.contains(&ply_idx) {
                if let Some(cap_piece) = captured
                    && !cleared_enemy_squares.iter().any(|(sq, _)| *sq == mv.to())
                {
                    cleared_enemy_squares.push((mv.to(), cap_piece));
                }
                if let Some(piece_after) = cur.board().piece_at(mv.to()) {
                    let mut atoms = vec![AtomPredicate::HasPiece(mv.to(), piece_after)];
                    for &(cap_sq, cap_piece) in &cleared_enemy_squares {
                        if cap_sq != mv.to() {
                            atoms.push(AtomPredicate::NotPiece(cap_sq, cap_piece));
                        }
                    }
                    stages.push(atoms);
                }
            }
        }
    }

    let parsed_setup = plan
        .setup_fen
        .parse::<Fen>()
        .ok()
        .and_then(|f| f.into_position(crate::chess::CastlingMode::Standard).ok());
    let base_flipped = match (base_structure, parsed_setup.as_ref()) {
        (Some(base), Some(pos)) => {
            let prefer_plan_side = base.primary_side() != plan.side;
            if prefer_plan_side && base.matches_oriented(pos, true) {
                true
            } else if base.matches_oriented(pos, false) {
                false
            } else {
                base.matches_oriented(pos, true)
            }
        }
        _ => false,
    };

    PlanSearchSpec {
        base_structure,
        base_flipped,
        stages,
    }
}

/// Find the closest plan matching a specific [`StructurePreset`], if one exists.
#[must_use]
pub fn plan_for_preset(preset: StructurePreset) -> Option<&'static StructurePlan> {
    PLANS
        .iter()
        .find(|p| p.presets.contains(&preset))
        .or_else(|| PLANS.iter().find(|p| p.family == preset.family()))
}

#[allow(dead_code)]
fn _piece_palette_used() -> [Piece; 12] {
    [WK, WQ, WR, WB, WN, WP, BK, BQ, BR, BB, BN, BP]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess::{Chess, Fen, Position, San};
    use crate::search::PositionQuery;
    use std::collections::HashSet;

    fn material_value(pos: &Chess, color: Color) -> i32 {
        let b = pos.board();
        let count = |role| b.colored_pieces_mask(color, role).count_ones() as i32;
        count(Role::Pawn)
            + count(Role::Knight) * 3
            + count(Role::Bishop) * 3
            + count(Role::Rook) * 5
            + count(Role::Queen) * 9
    }

    #[test]
    fn every_structure_plan_has_valid_balanced_fen_legal_moves_and_matches_its_presets() {
        let mut seen_ids = HashSet::new();
        for fam in StructureFamily::ALL {
            let plans = plans_for_family(fam);
            let white_count = plans.iter().filter(|p| p.side == Color::White).count();
            let black_count = plans.iter().filter(|p| p.side == Color::Black).count();
            assert!(
                white_count >= 2 && black_count >= 2,
                "family {fam:?} must have at least 2 White and 2 Black plans (got {white_count}W/{black_count}B)"
            );
            for plan in plans {
                let id_key = (plan.family as u8, plan.side as u8, plan.plan_number);
                assert!(
                    seen_ids.insert(id_key),
                    "duplicate PlanId for '{}' ({:?} {:?} #{})",
                    plan.title,
                    plan.family,
                    plan.side,
                    plan.plan_number
                );
                assert!(
                    !plan.game_label.is_empty() && !plan.game_label.starts_with("Model:"),
                    "plan '{}' must have clean GM game_label without 'Model:' prefix",
                    plan.title
                );
                let fen: Fen = plan
                    .setup_fen
                    .parse()
                    .unwrap_or_else(|e| panic!("invalid FEN for {}: {e}", plan.title));
                let pos: Chess = fen
                    .into_position(crate::chess::CastlingMode::Standard)
                    .unwrap_or_else(|e| panic!("illegal position for {}: {e}", plan.title));

                let w_mat = material_value(&pos, Color::White);
                let b_mat = material_value(&pos, Color::Black);
                assert!(
                    (w_mat - b_mat).abs() <= 1,
                    "unbalanced material ({w_mat} vs {b_mat}) in {}",
                    plan.title
                );

                assert!(
                    plan.animated_moves.len() >= 3,
                    "plan '{}' must have at least 3 legal animated plies (got {})",
                    plan.title,
                    plan.animated_moves.len()
                );
                assert_eq!(
                    pos.turn(),
                    plan.side,
                    "setup_fen turn must match plan.side for '{}'",
                    plan.title
                );
                for &ff_idx in plan.fast_forward_plies {
                    assert!(
                        ff_idx < plan.animated_moves.len(),
                        "fast_forward_plies index {ff_idx} out of bounds for '{}' (len {})",
                        plan.title,
                        plan.animated_moves.len()
                    );
                }
                let mut candidate_positions = vec![pos.clone()];
                let mut cur = pos.clone();
                for san_str in plan.animated_moves {
                    let san = San::Raw((*san_str).to_string());
                    let mv = san.to_move(&cur).unwrap_or_else(|e| {
                        panic!("illegal move '{san_str}' in '{}': {e}", plan.title)
                    });
                    cur = cur.play_unchecked(mv);
                    candidate_positions.push(cur.clone());
                }

                for &(from_sq, _to_sq) in plan.hint_arrows {
                    let piece = cur.board().piece_at(from_sq);
                    assert!(
                        piece.is_some_and(|p| p.color == plan.side),
                        "hint_arrow origin {from_sq:?} in '{}' ({}) must hold a {:?} piece at end of sequence",
                        plan.title,
                        plan.game_label,
                        plan.side
                    );
                }

                for &preset in plan.presets {
                    let comp = preset.to_query().compile();
                    assert!(
                        candidate_positions.iter().any(|p| comp.matches_position(p)),
                        "setup_fen for '{}' ({}) does not match preset {preset:?}",
                        plan.title,
                        plan.game_label
                    );
                    let (_, sqs, clauses) = preset.to_pattern_components();
                    let exported = PositionQuery {
                        squares: sqs,
                        extra_clauses: clauses,
                        ..PositionQuery::default()
                    };
                    let comp_exp = exported.compile();
                    assert!(
                        candidate_positions
                            .iter()
                            .any(|p| comp_exp.matches_position(p)),
                        "setup_fen for '{}' ({}) does not match exported pattern of {preset:?}",
                        plan.title,
                        plan.game_label
                    );
                }
            }
        }
    }

    #[test]
    fn every_substructure_preset_has_at_least_one_relevant_plan() {
        for preset in StructurePreset::ALL {
            let direct = PLANS
                .iter()
                .filter(|p| p.presets.contains(&preset))
                .count();
            assert!(
                direct >= 1,
                "preset {preset:?} must have at least 1 directly tagged plan"
            );
        }
    }

    #[test]
    fn no_boilerplate_or_book_references_in_plans() {
        let forbidden = [
            "engine-checked",
            "seize the initiative on the",
            "without creating tactical weaknesses",
            "Model:",
        ];
        for plan in PLANS {
            for term in forbidden {
                assert!(
                    !plan.title.contains(term) && !plan.summary.contains(term),
                    "forbidden term '{term}' found in plan '{}'",
                    plan.title
                );
            }
        }
    }

    #[test]
    fn plan_search_spec_builds_stages_and_preserves_landmark_plans() {
        for plan in PLANS {
            let spec = plan_search_spec(plan);
            assert!(
                !spec.stages.is_empty(),
                "plan '{}' produced empty search stages",
                plan.title
            );
            assert_eq!(find_plan(plan.id()), Some(plan));
        }

        let stonewall_b = find_plan(PlanId {
            family: StructureFamily::Stonewall,
            side: Color::White,
            plan_number: 1,
        })
        .expect("Stonewall White Plan 1");
        assert_eq!(stonewall_b.game_label, "Kunin – Nisipeanu, 2019");
        let spec = plan_search_spec(stonewall_b);
        assert_eq!(spec.base_structure, Some(StructurePreset::StonewallAny));
        assert_eq!(
            spec.stages,
            vec![
                vec![AtomPredicate::HasPiece(Square::D2, WB)],
                vec![AtomPredicate::HasPiece(Square::E1, WB)],
                vec![AtomPredicate::HasPiece(Square::H4, WB)],
            ]
        );
    }

    #[test]
    fn every_structure_plan_has_rich_summary() {
        for plan in PLANS {
            assert!(
                plan.summary.len() >= 120,
                "plan '{}' summary too short ({} chars)",
                plan.title,
                plan.summary.len()
            );
        }
    }

}

//! Original educational structure plans and animated piece maneuvers for
//! middlegame pawn formations in Brett.
//!
//! All prose descriptions and instructive setups in this module use standard,
//! original chess concepts and terminology so they illustrate classic plans
//! without copying external books or game scores.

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
    pub green_squares: &'static [Square],
    pub gold_squares: &'static [Square],
    pub arrows: &'static [(Square, Square)],
    pub animated_maneuver: Option<AnimatedManeuver>,
    /// Optional sequence of legal SAN moves played out on `setup_fen` in the mini-board preview.
    pub animated_moves: &'static [&'static str],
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
    // --- STONEWALL (6 plans: 3 White, 3 Black) ---
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::White,
        plan_number: 1,
        title: "Bc1-d2-e1-h4 bishop transfer",
        summary: "This multi-move maneuver transfers White's \"bad\" dark-squared bishop outside the c3-d4-e3-f4 pawn chain—often to exchange it for Black's key f6-knight (or, even better, Black's dark-squared bishop) or simply to keep nagging kingside tension. Clearing the bishop also connects the rooks and frees e1/d2 for other pieces. (This exact bishop reroute is also a classic theme in the French Defence.)",
        setup_fen: "r2q1rk1/pb2bppp/1pn1pn2/2pp4/3P1P2/2PBPN2/PP2Q1PP/RNB2RK1 w - - 2 10",
        search_preset: Some(StructurePreset::StonewallBd2e1h4),
        green_squares: &[Square::H4],
        gold_squares: &[Square::C1, Square::D2, Square::E1],
        arrows: &[
            (Square::C1, Square::D2),
            (Square::D2, Square::E1),
            (Square::E1, Square::H4),
        ],
        animated_maneuver: None,
        animated_moves: &["Bd2", "Rc8", "Be1", "Qc7", "Bh4"],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::White,
        plan_number: 2,
        title: "Establish outpost knight on e5",
        summary: "With pawns fixed on d4 and f4, e5 is White's permanent dream outpost: Black cannot drive a knight away with a pawn without fatally weakening the kingside. Once Ne5 is entrenched and backed up by Nd2-f3 (ready to recapture on e5 if traded), White gains a huge spatial grip that shields the center and acts as the launchpad for a kingside attack.",
        setup_fen: "r1bq1rk1/p3bppp/1pn1pn2/2pp4/3P1P2/2PBPN2/PP1N2PP/R1BQ1RK1 w - - 0 9",
        search_preset: Some(StructurePreset::StonewallClassic),
        green_squares: &[Square::E5, Square::F3],
        gold_squares: &[Square::D4, Square::F4, Square::D2],
        arrows: &[(Square::F3, Square::E5), (Square::D2, Square::F3)],
        animated_maneuver: None,
        animated_moves: &["Ne5", "Qc7", "Ndf3", "Nxe5", "Nxe5"],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::White,
        plan_number: 3,
        title: "Kingside rook lift (Rf3-h3) & attack",
        summary: "Once the e5-knight clamps down on the center and the f4-pawn opens the third rank, White swings the rook via f3 to h3 (or g3) directly toward Black's castled king. Combined with the light-squared bishop eyeing h7 and the queen joining on h5 or e2-h5, this classic rook lift creates mating threats even when the center remains closed.",
        setup_fen: "r2q1rk1/pb2bppp/1pn1pn2/2ppN3/3P1P2/2PBP3/PP1N2PP/R1BQ1RK1 w - - 2 10",
        search_preset: Some(StructurePreset::StonewallAny),
        green_squares: &[Square::F3, Square::H3, Square::H7],
        gold_squares: &[Square::E5, Square::F4],
        arrows: &[(Square::F1, Square::F3), (Square::F3, Square::H3)],
        animated_maneuver: None,
        animated_moves: &["Rf3", "Qc7", "Rh3"],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::Black,
        plan_number: 1,
        title: "Trade off bad bishop with ...b6 & ...Ba6",
        summary: "In the Black Stonewall (d5-e6-f5), the c8-bishop is hemmed in by its own pawns, while White's light-squared bishop on d3 is often White's best attacking piece. Playing ...b6 and ...Ba6 trades Black's worst minor piece for White's most dangerous one—eliminating kingside threats and leaving Black's knights to dominate the light squares, especially e4.",
        setup_fen: "rnbq1rk1/ppp1b1pp/4pn2/3p1p2/3P4/2PBPN2/PP1NQPPP/R1B2RK1 b - - 3 8",
        search_preset: Some(StructurePreset::StonewallBadBishopTrade),
        green_squares: &[Square::A6, Square::D3],
        gold_squares: &[Square::B6],
        arrows: &[(Square::B7, Square::B6), (Square::C8, Square::A6), (Square::A6, Square::D3)],
        animated_maneuver: None,
        animated_moves: &["b6", "Re1", "Ba6", "Bxa6", "Nxa6"],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::Black,
        plan_number: 2,
        title: "Central ...Ne4 outpost & ...c5 break",
        summary: "Anchoring a knight on e4 mirrors White's e5 outpost, choking White's central coordination and contesting the long diagonal. Pairing ...Ne4 with a timely ...c5 strike challenges White's d4-anchor before White can peacefully build a kingside attack, opening the c-file for Black's rooks.",
        setup_fen: "r2q1rk1/pbpnb1pp/1p2pn2/3p1p2/2PP4/1P2PNP1/PB3PBP/RN1Q1RK1 b - - 0 9",
        search_preset: Some(StructurePreset::StonewallC5Break),
        green_squares: &[Square::E4, Square::C5],
        gold_squares: &[Square::D5, Square::F5],
        arrows: &[(Square::F6, Square::E4), (Square::C7, Square::C5)],
        animated_maneuver: None,
        animated_moves: &["Ne4", "Qc2", "c5"],
    },
    StructurePlan {
        family: StructureFamily::Stonewall,
        side: Color::Black,
        plan_number: 3,
        title: "Queen transfer ...Qe8-h5 & ...g5 counterattack",
        summary: "When White leaves the center stable or fianchettoes on g2, Black can swing the queen via e8 to h5 to tie down White's kingside defenders and eye the weak light squares around White's king. Pushing ...g5 then pries open the g- or f-file, turning Black's space on the kingside into a direct counterattack.",
        setup_fen: "r1b1qrk1/pp2b1pp/2n1pn2/3p1p2/2PP4/2N1PNP1/PP3PBP/R1BQ1RK1 b - - 4 10",
        search_preset: Some(StructurePreset::StonewallNc6),
        green_squares: &[Square::H5, Square::G5],
        gold_squares: &[Square::E8, Square::F5],
        arrows: &[(Square::E8, Square::H5), (Square::G7, Square::G5)],
        animated_maneuver: None,
        animated_moves: &["Qh5", "b3", "g5"],
    },
    // --- BADEWANNE (4 plans: 2 White, 2 Black) ---
    StructurePlan {
        family: StructureFamily::Badewanne,
        side: Color::White,
        plan_number: 1,
        title: "Central e3-e4 push from the bathtub",
        summary: "The c4-d3-e3-f4 \"bathtub\" formation keeps White's center flexible while restraining Black's central breaks. Once White's pieces are coordinated behind it (Ne2, Bg2, Rf1), pushing e3-e4 seizes central space, activates the dark-squared bishop and f1-rook, and forces Black to decide whether to allow a strong d4/f5 follow-up.",
        setup_fen: "r3r1k1/pppq1ppp/2np1n2/4p3/1bP2Pb1/2NPP1P1/PP2N1BP/R1BQ1RK1 w - - 1 10",
        search_preset: Some(StructurePreset::BadewanneCentral),
        green_squares: &[Square::E4],
        gold_squares: &[Square::C4, Square::D3, Square::E3, Square::F4],
        arrows: &[(Square::E3, Square::E4)],
        animated_maneuver: None,
        animated_moves: &["e4"],
    },
    StructurePlan {
        family: StructureFamily::Badewanne,
        side: Color::White,
        plan_number: 2,
        title: "Kingside f4-f5 flank expansion",
        summary: "Instead of committing in the center with e4, White can keep the e3-d3 shell intact and launch f4-f5 directly against Black's fianchettoed king. This strike pries open the f-file for the rook, undermines Black's g6-pawn shield, and—if Black answers ...exf5 or ...gxf5—leaves lasting dark-square or e-file targets.",
        setup_fen: "r1bq1rk1/pp2ppbp/2np1np1/8/2P2P2/2NPP1P1/PP2N1BP/R1BQ1RK1 w - - 2 9",
        search_preset: Some(StructurePreset::BadewanneCentral),
        green_squares: &[Square::F5, Square::G6],
        gold_squares: &[Square::C4, Square::D3, Square::E3, Square::F4],
        arrows: &[(Square::F4, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["f5"],
    },
    StructurePlan {
        family: StructureFamily::Badewanne,
        side: Color::Black,
        plan_number: 1,
        title: "Flexible rim bathtub & ...f4 counterplay",
        summary: "Behind the compact c5-d6-e6-f5 shell, Black keeps the center solid while threatening flank expansion on both wings. Pushing ...f5-f4 cramps White's kingside, cuts off White's c1-bishop from the kingside, and creates a permanent wedge that supports a later ...g5 storm or piece infiltration on the dark squares.",
        setup_fen: "r1bq1rk1/pp2b1pp/2npp3/2p2p1n/1PP5/P1NP1NP1/4PPBP/1RBQ1RK1 b - - 1 11",
        search_preset: Some(StructurePreset::BadewanneFlexibleRim),
        green_squares: &[Square::F4, Square::C5],
        gold_squares: &[Square::D6, Square::E6],
        arrows: &[(Square::F5, Square::F4), (Square::C5, Square::B4)],
        animated_maneuver: None,
        animated_moves: &["f4"],
    },
    StructurePlan {
        family: StructureFamily::Badewanne,
        side: Color::Black,
        plan_number: 2,
        title: "Central ...d5 break against the d6-e6 shell",
        summary: "The c5-d6-e6-f5 setup gives Black solid control over d5, allowing Black to wait until White commits on the flanks before striking in the center. Playing ...d6-d5 frees Black's c8-bishop, challenges White's c4-pawn and g2-diagonal simultaneously, and converts Black's compact structure into an active central majority.",
        setup_fen: "r1bq1rk1/pp2b1pp/2nppn2/2p2p2/2P5/2NP1NP1/PP2PPBP/R1BQ1RK1 b - - 2 9",
        search_preset: Some(StructurePreset::BadewanneAny),
        green_squares: &[Square::D5, Square::E4],
        gold_squares: &[Square::C5, Square::D6, Square::E6, Square::F5],
        arrows: &[(Square::D6, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["d5"],
    },
    // --- CARLSBAD (7 plans: 4 White, 3 Black) ---
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 1,
        title: "Minority attack (b4-b5)",
        summary: "The signature Carlsbad plan: White advances the two queenside pawns (a- and b-) against Black's three (a-, b-, c-) to force a structural concession. After b4-b5, Black must either allow bxc6—leaving a backward, isolated c6-pawn on the half-open c-file—or capture ...cxb5, surrendering the c-file and leaving the d5-pawn isolated.",
        setup_fen: "r1bqrnk1/1p3p1p/2pb1np1/3p2B1/1P1P4/2NBPN2/2Q2PPP/1R3RK1 w - - 1 15",
        search_preset: Some(StructurePreset::CarlsbadMinorityAttack),
        green_squares: &[Square::B5, Square::C6],
        gold_squares: &[Square::B4, Square::D4],
        arrows: &[(Square::B4, Square::B5), (Square::B5, Square::C6)],
        animated_maneuver: None,
        animated_moves: &["b5", "Bd7", "bxc6", "Bxc6"],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 2,
        title: "Central f3 + e4 break",
        summary: "Instead of playing slowly on the queenside, White builds up in the center with Nge2, f2-f3, and e3-e4 (famous from Botvinnik's games). Pushing e4 takes over the center, opens lines for the f1-rook and dark-squared bishop, and creates a dangerous e4-e5 / kingside initiative before Black can organize counterplay on the e-file.",
        setup_fen: "2rqrnk1/pp2bppp/2p1bn2/3p2B1/3P4/2NBPP2/PPQ1N1PP/3R1RK1 w - - 3 13",
        search_preset: Some(StructurePreset::CarlsbadF3E4),
        green_squares: &[Square::E4],
        gold_squares: &[Square::D4, Square::F3],
        arrows: &[(Square::E3, Square::E4)],
        animated_maneuver: None,
        animated_moves: &["e4", "dxe4", "fxe4"],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 3,
        title: "Half-open e-file control & Ne5 outpost",
        summary: "Because the Carlsbad structure leaves White with a half-open e-file and pawns on d4 and e3, e5 is a natural staging post for a knight backed by Re1. From e5 the knight restricts Black's pieces, shields White from ...e5 counterplay, and forces Black into an awkward choice: tolerate the monster or capture ...Bxe5 / ...Nxe5 and give White a strong passed/attacking pawn.",
        setup_fen: "r1bqrnk1/pp2bppp/2p2n2/3p4/3P1B2/2NBPN2/PPQ2PPP/1R2R1K1 w - - 6 12",
        search_preset: Some(StructurePreset::CarlsbadAny),
        green_squares: &[Square::E5, Square::E1],
        gold_squares: &[Square::D4, Square::E3],
        arrows: &[(Square::F3, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["Ne5", "Ng6", "Bg3"],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 4,
        title: "Restrain ...b5 and occupy c5 outpost",
        summary: "When Black tries to stop the minority attack with ...b5, the c5-square immediately loses its pawn guard and becomes a permanent hole. White plays a4 to undermine or fix the queenside pawns (after axb5 cxb5, b5 itself is weak and the c-file opens) while rerouting a knight via Nd2-b3-c5 to dominate c5.",
        setup_fen: "r1bqrnk1/p3bppp/2p2n2/1p1p2B1/PP1P4/3BPN2/2QN1PPP/1R3RK1 w - - 0 15",
        search_preset: None,
        green_squares: &[Square::C5],
        gold_squares: &[Square::B4, Square::C6],
        arrows: &[
            (Square::A4, Square::B5),
            (Square::D2, Square::B3),
            (Square::B3, Square::C5),
        ],
        animated_maneuver: None,
        animated_moves: &["axb5", "cxb5", "Nb3", "Bd7", "Nc5"],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::White,
        plan_number: 5,
        title: "Kingside fianchetto (g3 + Bg2) central squeeze",
        summary: "Fianchettoing with g3 and Bg2 adds a long-range attacker aimed straight at Black's d5-pawn and queenside dark squares. Combined with central expansion (e3-e4) or queenside restraint (a4), the g2-bishop stays safely out of Black's kingside counterplay while steadily increasing pressure across the board.",
        setup_fen: "r1bqrnk1/pp2bppp/2p2n2/3p4/3P1B2/2N1PNP1/PPQ2PBP/1R2R1K1 w - - 0 12",
        search_preset: Some(StructurePreset::CarlsbadWhiteFianchetto),
        green_squares: &[Square::G2, Square::D5],
        gold_squares: &[Square::G3, Square::D4, Square::E3],
        arrows: &[(Square::E3, Square::E4), (Square::G2, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["e4"],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 1,
        title: "Plant a knight on e4 & kingside counterplay",
        summary: "Just as e5 is White's ideal outpost, e4 is Black's mirror-image anchor along the half-open e-file. Planting ...Ne4 blocks White's central break, clears the f-file for ...f5 or ...Qh4/...Rf6 lifts, and generates concrete kingside attacking chances that are often fast enough to punish a slow minority attack.",
        setup_fen: "r1bqrnk1/pp2bppp/2p2n2/3p4/3P1B2/2NBPN2/PPQ2PPP/1R3RK1 b - - 8 11",
        search_preset: Some(StructurePreset::CarlsbadAny),
        green_squares: &[Square::E4],
        gold_squares: &[Square::C6, Square::D5],
        arrows: &[(Square::F6, Square::E4)],
        animated_maneuver: None,
        animated_moves: &["Ne4"],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 2,
        title: "Queenside ...b5 counter-clamp & ...Nc4",
        summary: "Meeting White's b4 with ...a6 and ...b5 halts the minority attack in its tracks—at the cost of weakening c5, but in return carving out a powerful c4-outpost for Black's knight. By routing a knight via d7-b6-c4, Black locks down the queenside and keeps active piece play.",
        setup_fen: "r1bqr1k1/3n1ppp/p1pb1n2/1p1p2B1/1P1P4/2NBPN2/P1Q2PPP/1R3RK1 b - - 1 13",
        search_preset: None,
        green_squares: &[Square::B5, Square::C4],
        gold_squares: &[Square::C6, Square::D5],
        arrows: &[(Square::D7, Square::B6), (Square::B6, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["Nb6", "Rfe1", "Nc4"],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 3,
        title: "Exchange light-squared bishops with ...Bf5",
        summary: "In the Carlsbad, White's d3-bishop aims straight at Black's kingside while Black's c8-bishop is often hemmed in behind d5 and c6. Developing ...Bf5 to force ...Bxd3 Qxd3 trades Black's \"problem\" bishop for White's strongest attacking piece, easing Black's defense and simplifying toward a comfortable position.",
        setup_fen: "r1bqrnk1/pp2bppp/2p2n2/3p4/3P4/2NBPN2/PPQ2PPP/R1B2RK1 b - - 5 11",
        search_preset: Some(StructurePreset::CarlsbadAny),
        green_squares: &[Square::F5, Square::D3],
        gold_squares: &[Square::C6, Square::D5],
        arrows: &[(Square::C8, Square::F5), (Square::F5, Square::D3)],
        animated_maneuver: None,
        animated_moves: &["Bf5", "Rfe1", "Bxd3", "Qxd3"],
    },
    StructurePlan {
        family: StructureFamily::Carlsbad,
        side: Color::Black,
        plan_number: 4,
        title: "Black K-side fianchetto (...g6 + ...Bg7) pressure",
        summary: "Placing the dark-squared bishop on g7 transforms Black's play: instead of sitting passively on e7, the bishop fires directly at White's d4-pawn and discourages e3-e4. Combined with ...Ne4 and ...c5 ideas, the fianchetto gives Black active counterplay in the center while keeping the kingside resilient.",
        setup_fen: "r1bqr1k1/pp3pbp/2p2np1/3p4/3P4/2NBPN2/PPQ2PPP/1R2R1K1 b - - 0 12",
        search_preset: Some(StructurePreset::CarlsbadBlackFianchetto),
        green_squares: &[Square::G7, Square::E4],
        gold_squares: &[Square::G6, Square::D5],
        arrows: &[(Square::F6, Square::E4), (Square::G7, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["Ne4"],
    },
    // --- IQP & PANOV (9 plans: 5 White, 4 Black) ---
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 1,
        title: "Outpost knight on e5 vs e-pawn (no fianchetto)",
        summary: "The main compensation for an isolated d4-pawn is active piece play and firm control of the e5 and c5 outposts. Planting Ne5—backed by the d4-pawn and Re1—cuts Black's camp in two, prevents ...Nd5 consolidation, and lets White swing major and minor pieces toward Black's king while avoiding minor-piece trades.",
        setup_fen: "r1bq1rk1/1p2bppp/p1n1pn2/8/3P4/1BN2N2/PP3PPP/R1BQR1K1 w - - 5 11",
        search_preset: Some(StructurePreset::IqpVsEPawnNoFianchetto),
        green_squares: &[Square::E5],
        gold_squares: &[Square::D4, Square::E6],
        arrows: &[(Square::F3, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["Ne5"],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 2,
        title: "Central d4-d5 break to liquidate the IQP",
        summary: "The d4-pawn is not just a static weakness—it is a battering ram waiting for the right tactical moment. When White's rooks and minor pieces outgun Black on d5, pushing d4-d5 liquidates the isolated pawn on White's terms, blowing open the center and diagonals against an uncoordinated Black defense.",
        setup_fen: "r2q1rk1/1p2bppp/p1n1pn2/8/3P4/1BN2N2/PP1Q1PPP/R3R1K1 w - - 4 13",
        search_preset: Some(StructurePreset::IqpVsEPawnNoFianchetto),
        green_squares: &[Square::D5],
        gold_squares: &[Square::D4, Square::E6],
        arrows: &[(Square::D4, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["d5", "exd5", "Nxd5"],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 3,
        title: "Kingside rook lift (Re1-e3-g3/h3)",
        summary: "Because the isolated d4-pawn leaves the c- and e-files open and clears the third rank, White's e1-rook can swiftly transfer via e3 to g3 or h3. With Ne5 shutting out Black's defenders and the b3-bishop eyeing f7, this rook lift often turns White's temporary dynamic advantage into a decisive kingside mating attack.",
        setup_fen: "r2q1rk1/1p1bbppp/p1n1pn2/4N3/3P4/1BN5/PP1Q1PPP/R1B1R1K1 w - - 4 13",
        search_preset: Some(StructurePreset::IqpDynamic),
        green_squares: &[Square::E3, Square::G3, Square::H3],
        gold_squares: &[Square::D4, Square::E5],
        arrows: &[(Square::E1, Square::E3), (Square::E3, Square::G3)],
        animated_maneuver: None,
        animated_moves: &["Re3", "Rc8", "Rg3"],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 4,
        title: "Neutralize K-side fianchetto with Bg5 / Qd2-Bh6",
        summary: "Black's g7-bishop is the toughest defender against an IQP attack—it both shields the king and relentlessly x-rays d4. Lining up Qd2 and Bg5-h6 forces the trade of that fianchettoed bishop, stripping the dark squares around Black's king and removing a key attacker of the d4-pawn.",
        setup_fen: "r1bq1rk1/1p3pbp/p1n1pnp1/6B1/3P4/1BN2N2/PP1Q1PPP/R3R1K1 w - - 2 12",
        search_preset: Some(StructurePreset::IqpVsEPawnFianchetto),
        green_squares: &[Square::H6, Square::G7],
        gold_squares: &[Square::D4, Square::G5],
        arrows: &[(Square::G5, Square::H6)],
        animated_maneuver: None,
        animated_moves: &["Bh6", "Bxh6", "Qxh6"],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::White,
        plan_number: 5,
        title: "IQP vs c-pawn: seize open e-file & e5",
        summary: "When Black has a c6-pawn instead of an e6-pawn (typical of Panov/Caro-Kann IQP positions), the e-file is completely open rather than half-open. White should immediately contest it with Re1 and occupy e5 with a knight, using the extra open file and piece activity to keep Black tied down before ...Nd5 solidifies the blockade.",
        setup_fen: "r2q1rk1/pp1nbppp/2p1bn2/8/3P4/2NB1N2/PP3PPP/R1BQR1K1 w - - 4 11",
        search_preset: Some(StructurePreset::IqpVsCPawnNoFianchetto),
        green_squares: &[Square::E5, Square::E1],
        gold_squares: &[Square::D4, Square::C6],
        arrows: &[(Square::F3, Square::E5), (Square::E1, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["Ne5"],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::Black,
        plan_number: 1,
        title: "Blockade d5 & pressure d4 with ...Bf6",
        summary: "Nimzowitsch's golden rule against the IQP: first restrain and blockade the square directly in front of the isolated pawn (d5), stopping d4-d5 forever. Anchoring a knight on d5 and swinging ...Be7-f6 piles pressure onto d4 itself, forcing White's pieces into passive defense where their attacking momentum dies.",
        setup_fen: "r1bq1rk1/pp2bppp/2n1pn2/8/3P4/2NB1N2/PP3PPP/R1BQR1K1 b - - 4 10",
        search_preset: Some(StructurePreset::IqpBlockaded),
        green_squares: &[Square::D5, Square::F6],
        gold_squares: &[Square::D4],
        arrows: &[(Square::F6, Square::D5), (Square::E7, Square::F6), (Square::F6, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["Nd5", "a3", "Bf6"],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::Black,
        plan_number: 2,
        title: "Trade minor pieces toward an IQP endgame",
        summary: "Every pair of minor pieces traded makes White's isolated d4-pawn weaker: White loses the dynamic attackers that justify the structure, while the static weakness on d4 and the d5-hole become permanent endgame liabilities. Actively seeking clean swaps like ...Bxf3 brings Black closer to a dream endgame.",
        setup_fen: "r2q1rk1/1p2bppp/p1n1pn2/3b4/3P4/2NB1N2/PP3PPP/R1BQR1K1 b - - 2 12",
        search_preset: Some(StructurePreset::IqpVsEPawnNoFianchetto),
        green_squares: &[Square::D5, Square::D4],
        gold_squares: &[Square::C3, Square::F3],
        arrows: &[(Square::D5, Square::F3)],
        animated_maneuver: None,
        animated_moves: &["Bxf3", "Qxf3"],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::Black,
        plan_number: 3,
        title: "Fianchetto ...Bg7 pressure along the dark diagonal",
        summary: "Against an IQP, a fianchettoed g7-bishop exerts constant pressure along the h8-a1 diagonal straight onto d4. Pairing ...Bg7 with ...Na5 (chasing White's dangerous b3-bishop off the a2-g8 diagonal and eyeing c4) plus ...b5 or ...Nd5 strips White of attacking pieces while tightening the grip on the light and dark central squares.",
        setup_fen: "r1bq1rk1/1p3pbp/p1n1pnp1/8/3P4/1BN2N2/PP3PPP/R1BQR1K1 b - - 2 11",
        search_preset: Some(StructurePreset::IqpVsEPawnFianchetto),
        green_squares: &[Square::D4, Square::D5],
        gold_squares: &[Square::G7, Square::G6],
        arrows: &[(Square::G7, Square::D4), (Square::C6, Square::A5)],
        animated_maneuver: None,
        animated_moves: &["Na5", "Bc2", "b5"],
    },
    StructurePlan {
        family: StructureFamily::Iqp,
        side: Color::Black,
        plan_number: 4,
        title: "IQP vs c-pawn: ...Rc8 & ...Nd5 c-file pressure",
        summary: "With a c6-pawn guarding d5 and a rook on c8, Black controls the d5 blockade square securely while threatening to undermine White's queenside. Planting ...Nd5 blocks the d4-pawn, keeps White's bishops off key diagonals, and prepares either simplifying trades or a timely ...c5 break to fracture White's center.",
        setup_fen: "2rq1rk1/pp1nbppp/2p1bn2/8/3P4/2NB1N2/PP3PPP/R1BQR1K1 b - - 2 12",
        search_preset: Some(StructurePreset::IqpVsCPawnNoFianchetto),
        green_squares: &[Square::D5, Square::C8],
        gold_squares: &[Square::C6, Square::D4],
        arrows: &[(Square::F6, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["Nd5"],
    },
    // --- HANGING PAWNS (7 plans: 4 White, 3 Black) ---
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::White,
        plan_number: 1,
        title: "Central d4-d5 push with minor-piece backing",
        summary: "Hanging pawns on c4 and d4 control a wide swath of central squares, giving White space for piece mobilization—especially both bishops on d3 and b2. Once the rooks back the center, a well-timed d4-d5 advance opens the long a1-h8 diagonal, creates a dangerous passed d-pawn, or tears open lines toward Black's king.",
        setup_fen: "r3r1k1/pbqnbppp/1p2pn2/8/2PP4/2NB1N2/PB2QPPP/R2R2K1 w - - 3 14",
        search_preset: Some(StructurePreset::HangingPawnsVsNoFianchetto),
        green_squares: &[Square::D5],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::D4, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["d5"],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::White,
        plan_number: 2,
        title: "Kingside attack behind stable c4+d4 pawns",
        summary: "You don't always have to push the hanging pawns immediately: as long as c4 and d4 stand firm, they restrict Black's pieces and shield a direct kingside buildup. Planting Ne5 supported by d4 lets White pivot bishops, queen, and rooks toward h7 before Black can destabilize the center.",
        setup_fen: "r2qr1k1/pb1nbppp/1p2pn2/8/2PP4/2NB1N2/PB2QPPP/R2R2K1 w - - 2 13",
        search_preset: Some(StructurePreset::HangingPawnsClassic),
        green_squares: &[Square::E5, Square::H7],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::F3, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["Ne5"],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::White,
        plan_number: 3,
        title: "Advance c4-c5 to fix a queenside wedge",
        summary: "Pushing c4-c5 trades central fluidity for a cramping queenside space wedge, fixing Black's b6-pawn as a target and shutting in Black's b7-bishop. However, it leaves the d5-square permanently available to Black—so White plays c5 only when b6 is vulnerable or when Black cannot easily blockade d5 and attack d4.",
        setup_fen: "2rq1rk1/pb1nbppp/1p2pn2/8/2PP4/2NB1N2/PB2QPPP/R2R2K1 w - - 4 14",
        search_preset: Some(StructurePreset::HangingPawnsVsNoFianchetto),
        green_squares: &[Square::C5, Square::B6],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::C4, Square::C5)],
        animated_maneuver: None,
        animated_moves: &["c5"],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::White,
        plan_number: 4,
        title: "Neutralize K-side fianchetto before pushing d5",
        summary: "Black's g7-bishop x-rays d4 and makes a premature d4-d5 risky because the long dark diagonal opens. White therefore centralizes rooks (Rad1/Rac1) and seeks to trade or blunt the g7-bishop (e.g., via Bh6 or solidifying d4) first, ensuring that when d4-d5 lands, White's pieces dominate the newly opened lines.",
        setup_fen: "r2qr1k1/pb1n1pbp/1p2pnp1/8/2PP4/2NB1N2/PB1Q1PPP/R3R1K1 w - - 2 13",
        search_preset: Some(StructurePreset::HangingPawnsVsFianchetto),
        green_squares: &[Square::E4, Square::D5],
        gold_squares: &[Square::C4, Square::D4, Square::G7],
        arrows: &[(Square::A1, Square::D1), (Square::D4, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["Rad1", "Rc8", "d5"],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::Black,
        plan_number: 1,
        title: "Target c4 with ...Na5 & ...Rc8 to split the pair",
        summary: "Hanging pawns are strongest side by side and weakest when forced to advance under pressure. By hitting c4 with ...Na5 and ...Rc8, Black forces White into an awkward concession: pushing c5 hands Black the permanent d5-outpost, while defending passively lets Black pile up on c4 or win the c4-square.",
        setup_fen: "r2q1rk1/pb2bppp/1pn1pn2/8/2PP4/P1NB1N2/1B2QPPP/R2R2K1 b - - 2 14",
        search_preset: Some(StructurePreset::HangingPawnsClassic),
        green_squares: &[Square::A5, Square::C4],
        gold_squares: &[Square::D4],
        arrows: &[(Square::A8, Square::C8), (Square::C6, Square::A5), (Square::A5, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["Rc8", "Rdc1", "Na5"],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::Black,
        plan_number: 2,
        title: "Flank break ...b5 or ...e5 to force a decision",
        summary: "Striking the hanging pair with a flank pawn break like ...b6-b5 (or ...e6-e5) forces an immediate structural transformation. After ...b5 cxb5, White's d4-pawn is stranded as an isolated weakness and the c-file opens for Black's rooks; if White instead pushes c5, Black claims the d5-blockade square.",
        setup_fen: "2rqr1k1/pb2bppp/1pn1pn2/8/2PP4/2NB1N2/PB2QPPP/R2R2K1 b - - 2 14",
        search_preset: Some(StructurePreset::HangingPawnsVsNoFianchetto),
        green_squares: &[Square::B5, Square::C4],
        gold_squares: &[Square::B6, Square::C4, Square::D4],
        arrows: &[(Square::B6, Square::B5)],
        animated_maneuver: None,
        animated_moves: &["b5", "cxb5"],
    },
    StructurePlan {
        family: StructureFamily::HangingPawns,
        side: Color::Black,
        plan_number: 3,
        title: "K-side fianchetto: pile ...Bg7 + ...Rfd8 on d4",
        summary: "With the bishop on g7 beaming at d4 and rooks on d8 and c8, Black attacks both hanging pawns at once while keeping d5 firmly covered. Adding ...Na5 threatens both c4 and the d3-bishop, forcing White either to surrender a pawn or to push one of the pawns onto an unfavorable square.",
        setup_fen: "2rq1rk1/pb3pbp/1pn1pnp1/8/2PP4/P1NB1N2/1B2QPPP/2RR2K1 b - - 2 14",
        search_preset: Some(StructurePreset::HangingPawnsVsFianchetto),
        green_squares: &[Square::D4, Square::A5],
        gold_squares: &[Square::G7, Square::C4],
        arrows: &[(Square::G7, Square::D4), (Square::C6, Square::A5)],
        animated_maneuver: None,
        animated_moves: &["Na5"],
    },
    // --- MARÓCZY BIND (6 plans: 2 White, 4 Black) ---
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::White,
        plan_number: 1,
        title: "Maróczy clamp (no K-side fianchetto): restrain d5 & b5",
        summary: "White's pawns on c4 and e4 act like a vice over the d5-square, suffocating Black's two natural freeing breaks (...d5 and ...b5). Developing solidly with Be2, Be3, and f3 (preventing ...Ng4) leaves Black with very little oxygen, allowing White to improve pieces at leisure and plant a dominant knight on d5.",
        setup_fen: "r2q1rk1/1p2ppbp/p1bp1np1/8/2PBP3/2N2P2/PP1QB1PP/R4RK1 w - - 0 13",
        search_preset: Some(StructurePreset::MaroczyBindNoFianchetto),
        green_squares: &[Square::D5, Square::B5],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::C3, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["Nd5"],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::White,
        plan_number: 2,
        title: "Maróczy with K-side fianchetto (g3+Bg2): control d5",
        summary: "Adding g3 and Bg2 supercharges White's grip on the d5-outpost and neutralizes Black's g7-bishop along the long diagonal. Because White's bishop supports d5 from afar and keeps the kingside rock-solid, a knight landing on d5 is nearly impossible to dislodge without conceding a crippling pawn structure.",
        setup_fen: "r2q1rk1/pp2ppbp/2bp1np1/8/2PBP3/2N3P1/PP3PBP/R2Q1RK1 w - - 1 12",
        search_preset: Some(StructurePreset::MaroczyBindFianchetto),
        green_squares: &[Square::D5],
        gold_squares: &[Square::C4, Square::E4, Square::G2],
        arrows: &[(Square::C3, Square::D5), (Square::G2, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["Nd5"],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::Black,
        plan_number: 1,
        title: "Maróczy queenside break with ...a6 & ...b5",
        summary: "The most direct way to escape the Maróczy straitjacket is to attack its c4-pillar on the queenside. Preparing ...a6, ...Rb8, and ...b7-b5 undermines White's grip on d5, opens the b-file for Black's rook and g7-bishop, and forces White to give up either the bind or queenside dark squares.",
        setup_fen: "1r1q1rk1/1p2ppbp/p1bp1np1/8/2P1P3/2N1BP2/PP1QB1PP/R4RK1 b - - 2 13",
        search_preset: Some(StructurePreset::MaroczyBindNoFianchetto),
        green_squares: &[Square::B5, Square::C4],
        gold_squares: &[Square::A6, Square::D6],
        arrows: &[(Square::B7, Square::B5)],
        animated_maneuver: None,
        animated_moves: &["b5"],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::Black,
        plan_number: 2,
        title: "Maróczy kingside ...f5 strike",
        summary: "When White commits to g3+Bg2 and locks down the queenside, Black's best counterplay often lies on the other wing. Retreating the knight (...Ne8 or ...Nd7) clears the f-pawn and unleashes the g7-bishop, so ...f7-f5 hits the e4-pillar of the bind and generates sharp kingside play.",
        setup_fen: "r2qnrk1/pp2ppbp/2bp2p1/8/2PBP3/2N3P1/PP3PBP/R2Q1RK1 b - - 2 12",
        search_preset: Some(StructurePreset::MaroczyBindFianchetto),
        green_squares: &[Square::F5, Square::E4],
        gold_squares: &[Square::D6, Square::G7],
        arrows: &[(Square::F7, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["f5"],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::Black,
        plan_number: 3,
        title: "Trade pieces to ease Maróczy cramp",
        summary: "A spatial bind hurts most when the board is crowded with pieces fighting for the same few squares. Actively seeking minor-piece exchanges—especially ...Nxd4 Bxd4 or trading dark-squared bishops—gives Black breathing room, reduces White's attacking potential, and makes it far easier to prepare ...b5 or ...d5 later.",
        setup_fen: "r2q1rk1/1p1bppbp/p1np1np1/8/2PNP3/2N1BP2/PP1QB1PP/R4RK1 b - - 2 12",
        search_preset: Some(StructurePreset::MaroczyBindNoFianchetto),
        green_squares: &[Square::D4],
        gold_squares: &[Square::C6, Square::G7],
        arrows: &[(Square::C6, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["Nxd4", "Bxd4"],
    },
    StructurePlan {
        family: StructureFamily::Maroczy,
        side: Color::Black,
        plan_number: 4,
        title: "Queenside regrouping (...Qa5 + ...Rfc8)",
        summary: "Placing the queen on a5 pins the c3-knight and pressures a2/c4, while swinging the f8-rook to c8 (leaving the a8-rook ready for b8) targets the c4-pawn directly. This flexible Hedgehog-like regrouping ties White's pieces to defending c4 and sets up concrete ...b5 or ...Ne5 counterstrokes.",
        setup_fen: "r2q1rk1/1p1bppbp/p2p1np1/8/2PBP3/2N2P2/PP1QB1PP/R4RK1 b - - 0 13",
        search_preset: Some(StructurePreset::MaroczyBindNoFianchetto),
        green_squares: &[Square::A5, Square::C8, Square::C4],
        gold_squares: &[Square::B7, Square::D6],
        arrows: &[
            (Square::D8, Square::A5),
            (Square::F8, Square::C8),
            (Square::C8, Square::C4),
        ],
        animated_maneuver: None,
        animated_moves: &["Qa5", "Rfd1", "Rfc8"],
    },
    // --- HEDGEHOG (4 plans: 2 White, 2 Black) ---
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::White,
        plan_number: 1,
        title: "Anti-Hedgehog space grab with f4-f5",
        summary: "Because Black's Hedgehog pawns stay coiled on the sixth rank (a6-b6-d6-e6), White enjoys a huge space advantage and can build up peacefully on the kingside. Pushing f4-f5 attacks the e6-nerve center of Black's shell, forcing concessions on the light squares or prying open the f-file before Black's counterbreaks land.",
        setup_fen: "r4rk1/1bqnbppp/pp1ppn2/8/2PQP3/1PN3P1/PB2NPBP/2RR2K1 w - - 4 13",
        search_preset: Some(StructurePreset::HedgehogVsBg2),
        green_squares: &[Square::F5, Square::E6],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::F2, Square::F4), (Square::F4, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["f4", "Rac8", "f5"],
    },
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::White,
        plan_number: 2,
        title: "Prophylactic b3 + Rac1 & pressure on b6/d6",
        summary: "The Hedgehog thrives on overextended opponents, so White's strongest positional antidote is calm prophylaxis. Reinforcing c4 with b3, placing rooks on c1 and d1 to x-ray Black's c-file and d6-pawn, and keeping Nd5 ready denies both ...b5 and ...d5 while steadily cramping Black's pieces.",
        setup_fen: "r2q1rk1/1b1nbppp/pp1ppn2/8/2P1P3/1PNB1N2/PB1Q1PPP/R3R1K1 w - - 0 13",
        search_preset: Some(StructurePreset::Hedgehog),
        green_squares: &[Square::C1, Square::D5],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::A1, Square::C1), (Square::C3, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["Rac1"],
    },
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::Black,
        plan_number: 1,
        title: "Hedgehog queenside break with ...b5",
        summary: "The Hedgehog looks passive, but it is a coiled spring waiting to strike with either ...b5 or ...d5. Timing ...b6-b5 when White's pieces drift away from the queenside shatters White's c4-clamp, opens the long diagonal for the b7-bishop, and suddenly activates every Black piece tucked behind the sixth rank.",
        setup_fen: "r4rk1/1bqnbppp/pp1ppn2/8/2PQP3/1PN2NP1/PB3PBP/2RR2K1 b - - 6 13",
        search_preset: Some(StructurePreset::Hedgehog),
        green_squares: &[Square::B5, Square::C4],
        gold_squares: &[Square::A6, Square::B6, Square::D6, Square::E6],
        arrows: &[(Square::B6, Square::B5)],
        animated_maneuver: None,
        animated_moves: &["b5"],
    },
    StructurePlan {
        family: StructureFamily::Hedgehog,
        side: Color::Black,
        plan_number: 2,
        title: "Hedgehog central liberation with ...d5",
        summary: "The ...d6-d5 thrust is the Hedgehog's classic central counterpunch—especially potent when White's queen or rooks line up awkwardly on the d-file or e4 is under-defended. Blowing open the center releases Black's bishops and turns White's extra space into exposed targets.",
        setup_fen: "r4rk1/1bqnbppp/pp1ppn2/8/2PQP3/1PN3P1/PB2NPBP/2RR2K1 b - - 4 13",
        search_preset: Some(StructurePreset::HedgehogVsBg2),
        green_squares: &[Square::D5, Square::E4],
        gold_squares: &[Square::D6, Square::E6, Square::F6],
        arrows: &[(Square::D6, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["d5"],
    },
    // --- SICILIAN STRUCTURES (8 plans: 4 White, 4 Black) ---
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::White,
        plan_number: 1,
        title: "Boleslavsky d5 outpost: Bxf6 Bxf6 Nd5",
        summary: "When Black accepts the Boleslavsky structure (...e5 leaving a backward d6-pawn and a permanent hole on d5), White's classic positional sequence is Bxf6 Bxf6 followed by Nd5. Eliminating the f6-knight removes the main defender of d5, allowing White to plant an untouchable knight in the heart of Black's position while targeting d6.",
        setup_fen: "r1bq1rk1/3nbppp/pp1p1n2/4p1B1/P3P3/1NN5/1PP1BPPP/R2Q1RK1 w - - 0 11",
        search_preset: Some(StructurePreset::Boleslavsky),
        green_squares: &[Square::D5],
        gold_squares: &[Square::F6, Square::D6],
        arrows: &[(Square::G5, Square::F6), (Square::C3, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["Bxf6", "Bxf6", "Nd5"],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::White,
        plan_number: 2,
        title: "Najdorf vs ...e5: f4-f5 & d5 pressure",
        summary: "Against Black's ...e5 setup, White combines control of the d5-hole with a kingside space grab via f4-f5. Advancing f5 clamps down on Black's dark squares, stops ...f5 counterplay, and prepares a kingside pawn storm (g4-g5) before Black can liquidate the d6-weakness with ...d5.",
        setup_fen: "2rq1rk1/1b1nbppp/p2p1n2/1p2p3/4PP2/PNN1BB2/1PP3PP/R2Q1RK1 w - - 3 13",
        search_preset: Some(StructurePreset::NajdorfE5VsF4),
        green_squares: &[Square::F5, Square::D5],
        gold_squares: &[Square::F4, Square::E5],
        arrows: &[(Square::F4, Square::F5), (Square::C3, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["f5"],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::White,
        plan_number: 3,
        title: "Scheveningen kingside pawn storm (g4-g5)",
        summary: "Against Black's flexible d6-e6 \"small center\" (as in the Keres Attack or English Attack), White castles queenside or keeps the center closed and launches g4-g5. Driving away the f6-knight strips the kingside's best defender and opens the g-file and h5-square for a direct attack on Black's king.",
        setup_fen: "r1bq1rk1/1p1nbppp/p2ppn2/8/3NP1P1/2N1BP2/PPPQ3P/2KR1B1R w - - 2 11",
        search_preset: Some(StructurePreset::Scheveningen),
        green_squares: &[Square::G5, Square::F6],
        gold_squares: &[Square::G4, Square::D6, Square::E6],
        arrows: &[(Square::G4, Square::G5)],
        animated_maneuver: None,
        animated_moves: &["g5"],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::White,
        plan_number: 4,
        title: "Dragon Yugoslav attack (h4-h5 & Bh6)",
        summary: "In opposite-side castling against the Dragon, speed is everything: White throws the h-pawn straight down the board (h4-h5) to rip open the h-file for the rook and queen. Simultaneously, Bh6 trades off Black's prized g7-bishop—removing the cornerstone of Black's king shelter and leaving the dark squares around g8 defenseless.",
        setup_fen: "r1bq1rk1/pp2ppbp/2np1np1/8/3NP2P/2N1BP2/PPPQ2P1/2KR1B1R w - - 1 10",
        search_preset: Some(StructurePreset::Dragon),
        green_squares: &[Square::H5, Square::H6],
        gold_squares: &[Square::G6, Square::G7],
        arrows: &[(Square::H4, Square::H5), (Square::E3, Square::H6)],
        animated_maneuver: None,
        animated_moves: &["h5"],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::Black,
        plan_number: 1,
        title: "Najdorf classical ...b5 expansion & ...d5 break",
        summary: "Black's extra central pawn (d- and e- vs White's e-pawn) and half-open c-file fuel two intertwined plans: grabbing queenside space with ...b7-b5 (chasing White's knights and undermining e4) and striking with the liberating ...d6-d5 break. Once ...d5 succeeds without tactical damage, Black's structural weaknesses vanish and the bishop pair comes alive.",
        setup_fen: "rnb2rk1/1pq1bppp/p2ppn2/8/P2NPP2/2N1B3/1PP1B1PP/R2Q1RK1 b - - 0 10",
        search_preset: Some(StructurePreset::NajdorfStructure),
        green_squares: &[Square::B5, Square::D5],
        gold_squares: &[Square::A6, Square::D6, Square::E6],
        arrows: &[(Square::B7, Square::B5), (Square::D6, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["b5"],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::Black,
        plan_number: 2,
        title: "Najdorf queenside ...b5 + ...Bb7 counterplay",
        summary: "When White commits to opposite-side castling and a kingside attack, Black races on the queenside with ...b5 and ...Bb7. The b7-bishop directly pins down White's e4-pawn and sweeps the long diagonal toward White's castled king, while ...b5-b4 threatens to dislodge the c3-knight and open lines to c2.",
        setup_fen: "r1bqkb1r/3n1pp1/p2ppn1p/1p6/3NP1P1/2N1BP2/PPPQ3P/2KR1B1R b kq - 1 10",
        search_preset: Some(StructurePreset::NajdorfQueensideB5),
        green_squares: &[Square::B7, Square::E4],
        gold_squares: &[Square::B5, Square::A6],
        arrows: &[(Square::C8, Square::B7), (Square::B7, Square::E4)],
        animated_maneuver: None,
        animated_moves: &["Bb7"],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::Black,
        plan_number: 3,
        title: "Scheveningen central ...d5 liberation",
        summary: "Black's compact d6-e6 center is remarkably resilient—it denies White any permanent hole on d5 while preparing a sudden counterstrike. Once Black's rooks reach c8 and d8 and the king is safe, pushing ...d6-d5 meets a flank attack in the center, trading off White's spatial edge and unleashing Black's bishops.",
        setup_fen: "2rq1rk1/1p1bbppp/p1nppn2/8/3NP3/2N1B3/PPP1BPPP/R2Q1RK1 b - - 4 11",
        search_preset: Some(StructurePreset::Scheveningen),
        green_squares: &[Square::D5, Square::E4],
        gold_squares: &[Square::D6, Square::E6],
        arrows: &[(Square::D6, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["d5"],
    },
    StructurePlan {
        family: StructureFamily::Sicilian,
        side: Color::Black,
        plan_number: 4,
        title: "Dragon c-file ...Rc8 & ...Nc4 counterattack",
        summary: "In the Dragon race, Black cannot defend passively—counterplay on the c-file against White's queenside king is mandatory. Stacking heavy pieces on c8 and leaping ...Ne5-c4 attacks b2 and White's key e3-bishop simultaneously (often even sacrificing the exchange on c3 to shatter White's king shelter and let the g7-bishop slice through the dark squares).",
        setup_fen: "2rq1rk1/pp1bppbp/3p1np1/4n3/3NP3/2N1BP2/PPPQ2PP/2KR1B1R b - - 3 11",
        search_preset: Some(StructurePreset::Dragon),
        green_squares: &[Square::C4, Square::C2],
        gold_squares: &[Square::G7, Square::C8],
        arrows: &[(Square::E5, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["Nc4", "Bxc4", "Rxc4"],
    },
    // --- SLAV & CARO-KANN (4 plans: 2 White, 2 Black) ---
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::White,
        plan_number: 1,
        title: "Caro-Kann Formation: Ne5 outpost & kingside play",
        summary: "In the Carlsbad-like/Caro-Kann pawn skeleton (White d4 vs Black c6, open e-file), White enjoys an uncontested e5-outpost and freer kingside piece flow. Developing Bd3/Bf4 and planting Ne5 cramps Black's kingside defenders and lays the groundwork for a kingside attack or a well-timed c4 break.",
        setup_fen: "r2q1rk1/pp1nbppp/2p1pn2/8/3P2b1/2P2N2/PP1NBPPP/R1BQ1RK1 w - - 2 10",
        search_preset: Some(StructurePreset::SlavCaroKann),
        green_squares: &[Square::E5, Square::D3],
        gold_squares: &[Square::D4, Square::C3],
        arrows: &[(Square::H2, Square::H3), (Square::F3, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["h3", "Bh5", "Ne5"],
    },
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::White,
        plan_number: 2,
        title: "Open Slav: central e3-e4 push",
        summary: "When Black surrenders the center with ...dxc4, White's natural reward is to occupy the full center with e3-e4. This push grabs space, opens the c1-h6 diagonal for the dark-squared bishop, and forces Black to react immediately with ...c5 or ...e5 before White's central pawns roll forward.",
        setup_fen: "r1bq1rk1/pp1nbppp/2p1pn2/8/3P4/2N1PN2/PP2BPPP/R1BQ1RK1 w - - 0 8",
        search_preset: Some(StructurePreset::SlavMainline),
        green_squares: &[Square::E4],
        gold_squares: &[Square::D4, Square::E3],
        arrows: &[(Square::E3, Square::E4)],
        animated_maneuver: None,
        animated_moves: &["e4"],
    },
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::Black,
        plan_number: 1,
        title: "Caro-Kann Formation: develop LSB & prepare ...c5",
        summary: "The whole point of playing ...c6 instead of ...e6 is to keep the c8-bishop outside the pawn chain before closing the diagonal. Developing ...Bf5 or ...Bg4 solves Black's classic \"French bishop\" problem early, after which ...e6 and a well-timed ...c5 challenge White's d4-center on equal terms.",
        setup_fen: "r1bq1rk1/pp2pppp/2pb1n2/8/3P4/2PB1N2/PP3PPP/R1BQ1RK1 b - - 1 9",
        search_preset: Some(StructurePreset::SlavCaroKann),
        green_squares: &[Square::G4, Square::C5],
        gold_squares: &[Square::C6, Square::D4],
        arrows: &[(Square::C8, Square::G4), (Square::C6, Square::C5)],
        animated_maneuver: None,
        animated_moves: &["Bg4", "Be2", "c5"],
    },
    StructurePlan {
        family: StructureFamily::Slav,
        side: Color::Black,
        plan_number: 2,
        title: "Open Slav: ...c6-c5 central counterstrike",
        summary: "Allowing White to keep an unchallenged d4+e4 pawn center would quickly leave Black suffocated. Striking immediately with ...c6-c5 attacks White's d4-anchor, opens the c-file and the a8-h1 diagonal, and transforms the game into dynamic piece play where Black's solid structure holds firm.",
        setup_fen: "r1bq1rk1/pp1nbppp/2p1pn2/8/3PP3/2N2N2/PP3PPP/R1BQKB1R b KQ - 0 8",
        search_preset: Some(StructurePreset::SlavMainline),
        green_squares: &[Square::C5, Square::D4],
        gold_squares: &[Square::C6, Square::E6],
        arrows: &[(Square::C6, Square::C5)],
        animated_maneuver: None,
        animated_moves: &["c5"],
    },
    // --- SEMI-SLAV / TRIANGLE (4 plans: 2 White, 2 Black) ---
    StructurePlan {
        family: StructureFamily::SemiSlav,
        side: Color::White,
        plan_number: 1,
        title: "Central e3-e4 break against the Semi-Slav triangle",
        summary: "Black's solid c6-d5-e6 triangle locks in the c8-bishop, giving White a lead in piece freedom. By consolidating with Bd3, O-O, and Re1 and then pushing e3-e4, White rips open the center while Black's light-squared bishop is still stuck on c8, seizing the initiative and kingside attacking lanes.",
        setup_fen: "r1bq1rk1/pp1nbppp/2p1pn2/3p4/2PP4/2NBPN2/PP3PPP/R1BQR1K1 w - - 4 9",
        search_preset: Some(StructurePreset::SlavFormation),
        green_squares: &[Square::E4],
        gold_squares: &[Square::D4, Square::E3],
        arrows: &[(Square::E3, Square::E4)],
        animated_maneuver: None,
        animated_moves: &["e4"],
    },
    StructurePlan {
        family: StructureFamily::SemiSlav,
        side: Color::White,
        plan_number: 2,
        title: "Meran e4-e5 central advance & kingside initiative",
        summary: "In the Meran, Black spends tempi on ...dxc4, ...a6, and ...b5 to win queenside space and fianchetto on b7. White punishes that flank investment in the center with e4-e5—driving the f6-knight off the kingside, opening the b1-h7 diagonal for Bd3, and launching a fierce central and kingside initiative.",
        setup_fen: "r1b2rk1/2qnbppp/p1p1pn2/1p6/3PP3/2NB1N2/PP3PPP/R1BQR1K1 w - - 0 11",
        search_preset: Some(StructurePreset::SemiSlavMeran),
        green_squares: &[Square::E5, Square::H7],
        gold_squares: &[Square::D4, Square::E4],
        arrows: &[(Square::E4, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["e5"],
    },
    StructurePlan {
        family: StructureFamily::SemiSlav,
        side: Color::Black,
        plan_number: 1,
        title: "Semi-Slav ...dxc4 and ...b5/...c5 liberation",
        summary: "Black holds the rock-solid c6-d5-e6 triangle only until development is nearly ready, then releases the tension with ...dxc4 (often gaining a tempo on White's d3-bishop) followed by ...b5 and ...c5. This two-step liberation wins queenside space, opens the b7-diagonal for the trapped c8-bishop, and immediately challenges White's center.",
        setup_fen: "r1bqkb1r/pp1n1ppp/2p1pn2/3p4/2PP4/2NBPN2/PP3PPP/R1BQK2R b KQkq - 2 6",
        search_preset: Some(StructurePreset::SlavFormation),
        green_squares: &[Square::C4, Square::B5],
        gold_squares: &[Square::C6, Square::D5, Square::E6],
        arrows: &[(Square::D5, Square::C4), (Square::B7, Square::B5)],
        animated_maneuver: None,
        animated_moves: &["dxc4", "Bxc4", "b5"],
    },
    StructurePlan {
        family: StructureFamily::SemiSlav,
        side: Color::Black,
        plan_number: 2,
        title: "Meran ...Bb7 fianchetto & ...c5 counterplay",
        summary: "Having gained space on the queenside with ...a6 and ...b5, Black transforms the once-hemmed-in c8-bishop into a monster on b7 aimed directly at e4 and White's kingside. Following up with ...c6-c5 breaks up White's d4-e4 center and unleashes the full power of the long light-squared diagonal.",
        setup_fen: "r1bq1rk1/2pnbppp/p3pn2/1p6/3PP3/2NB1N2/PP2QPPP/R1B2RK1 b - - 0 10",
        search_preset: Some(StructurePreset::SemiSlavMeran),
        green_squares: &[Square::B7, Square::E4],
        gold_squares: &[Square::A6, Square::B5, Square::E6],
        arrows: &[(Square::C8, Square::B7), (Square::C7, Square::C5)],
        animated_maneuver: None,
        animated_moves: &["Bb7", "Rd1", "c5"],
    },
    // --- GRÜNFELD (5 plans: 2 White, 3 Black) ---
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::White,
        plan_number: 1,
        title: "Grünfeld d4-d5 passed-pawn advance",
        summary: "White accepted Black's hypermodern invitation to build a massive d4+e4 center—now the goal is to push d4-d5 before Black's pieces can dismantle it. Advancing d5 gains a protected passed pawn (or drives Black's c6-knight backward), blocks the g7-bishop's view of d4, and restricts Black's queenside development.",
        setup_fen: "r1bq1rk1/pp2ppbp/2n3p1/8/3PP3/2P1BN2/P3BPPP/R2Q1RK1 w - - 4 10",
        search_preset: Some(StructurePreset::GrunfeldCenter),
        green_squares: &[Square::D5],
        gold_squares: &[Square::D4, Square::E4],
        arrows: &[(Square::D4, Square::D5), (Square::A1, Square::C1)],
        animated_maneuver: None,
        animated_moves: &["d5", "Na5", "Rc1"],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::White,
        plan_number: 2,
        title: "Consolidate passed d5-pawn & open c-file",
        summary: "Once the d5-pawn is established, it splits the board and cramps Black's camp—provided it doesn't become overextended and picked off. Placing a rook on the open c-file (Rc1) and backing d5 with pieces stops Black's ...e6 and ...b5 counterplay, letting White gradually nurse the passed pawn into a decisive weapon.",
        setup_fen: "r1bq1rk1/pp2ppbp/2n3p1/3P4/4P3/4BN2/PP2BPPP/R2Q1RK1 w - - 0 12",
        search_preset: Some(StructurePreset::GrunfeldD5PassedPawn),
        green_squares: &[Square::C1, Square::D5],
        gold_squares: &[Square::D5, Square::E4],
        arrows: &[(Square::A1, Square::C1)],
        animated_maneuver: None,
        animated_moves: &["Rc1"],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::Black,
        plan_number: 1,
        title: "Grünfeld pressure on d4 with ...c5 and ...Bg7",
        summary: "The core hypermodern philosophy of the Grünfeld: let White build a big center, then bombard it from afar with ...Bg7, ...Nc6, and the ...c5 strike. Capturing ...cxd4 (or piling on with ...Bg4 and ...Qa5) aims to destroy White's d4-pillar or force concessions that leave White's center fractured.",
        setup_fen: "r1bq1rk1/pp2ppbp/2n3p1/2p5/3PP3/2P1BN2/P3BPPP/R2Q1RK1 b - - 5 10",
        search_preset: Some(StructurePreset::GrunfeldCenter),
        green_squares: &[Square::D4],
        gold_squares: &[Square::C5, Square::G7],
        arrows: &[(Square::C5, Square::D4), (Square::C8, Square::G4), (Square::G7, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["cxd4", "cxd4", "Bg4"],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::Black,
        plan_number: 2,
        title: "Undermine passed d5-pawn with ...e6",
        summary: "If White's passed d5-pawn is allowed to sit comfortably, it can strangle Black's position. Striking at its head with ...e7-e6 challenges the pawn chain directly—opening the e-file for Black's rook, activating the g7-bishop, and carving out strong dark-square outposts like c5 or e5 for Black's knights.",
        setup_fen: "r1bq1rk1/pp1nppbp/2n3p1/3P4/4P3/2N1BN2/PP2BPPP/R2Q1RK1 b - - 0 12",
        search_preset: Some(StructurePreset::GrunfeldD5PassedPawn),
        green_squares: &[Square::E6, Square::D5],
        gold_squares: &[Square::G7, Square::C5],
        arrows: &[(Square::E7, Square::E6)],
        animated_maneuver: None,
        animated_moves: &["e6"],
    },
    StructurePlan {
        family: StructureFamily::Grunfeld,
        side: Color::Black,
        plan_number: 3,
        title: "Push 2-vs-1 queenside majority (...b5 & ...a5)",
        summary: "A classic Grünfeld endgame trump: after queenside exchanges on c3/d4, Black frequently emerges with a healthy 2-vs-1 (a- and b-pawn vs White's lone a-pawn) queenside majority. Trading down pieces neutralizes White's central/kingside initiative and lets Black march ...b5 and ...a5 to create an unstoppable outside passed pawn.",
        setup_fen: "2rq1rk1/pp2ppbp/2n1b1p1/8/4P3/P3BN2/4BPPP/2RQR1K1 b - - 0 15",
        search_preset: Some(StructurePreset::GrunfeldQueensideMajority),
        green_squares: &[Square::B5, Square::A5],
        gold_squares: &[Square::A7, Square::B7],
        arrows: &[(Square::B7, Square::B5), (Square::A7, Square::A5)],
        animated_maneuver: None,
        animated_moves: &["b5", "h3", "a5"],
    },
    // --- BOTVINNIK (4 plans: 2 White, 2 Black) ---
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::White,
        plan_number: 1,
        title: "Botvinnik System: Ne2 + kingside f4 break",
        summary: "White's c4-d3-e4 setup clamps down on d5 at the cost of a static hole on d4—so White puts the knights on c3 and e2 (keeping the g2-bishop unobstructed and guarding d4) before launching f2-f4. This kingside lever opens the f-file, expands White's space, and builds a strong kingside attack while keeping Black's ...Nd4 under tight control.",
        setup_fen: "r2q1rk1/ppp2pbp/2npbnp1/4p3/2P1P3/2NP2P1/PP2NPBP/R1BQ1RK1 w - - 5 9",
        search_preset: Some(StructurePreset::Botvinnik),
        green_squares: &[Square::F4, Square::D5],
        gold_squares: &[Square::C4, Square::D3, Square::E4, Square::E2],
        arrows: &[(Square::F2, Square::F4), (Square::F4, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["f4"],
    },
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::White,
        plan_number: 2,
        title: "Flexible Botvinnik triangle (Ne2 before f4)",
        summary: "Developing Nge2 before touching the f-pawn is a crucial move-order subtlety: it keeps the g2-bishop's diagonal open, reinforces c3 and d4 against ...Nd4 leaps, and avoids giving Black's c8-bishop a pin on g4. Once development and castling are complete, White stays flexible between f2-f4 and queenside expansion (Rb1 + b4).",
        setup_fen: "r1bq1rk1/ppp2pbp/2np1np1/4p3/2P1P3/2NP2P1/PP3PBP/R1BQK1NR w KQ - 0 9",
        search_preset: Some(StructurePreset::BotvinnikTriangle),
        green_squares: &[Square::E2, Square::F4],
        gold_squares: &[Square::C4, Square::D3, Square::E4],
        arrows: &[(Square::G1, Square::E2), (Square::F2, Square::F4)],
        animated_maneuver: None,
        animated_moves: &["Nge2", "Be6", "O-O", "Qd7", "f4"],
    },
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::Black,
        plan_number: 1,
        title: "Anti-Botvinnik ...Nd4 outpost & ...c6-b5 play",
        summary: "Because White's c4-d3-e4 pawns leave d4 permanently unguarded by pawns, Black's primary positional goal is to seize the d4-outpost with a knight. Pairing ...Nd4 with queenside expansion (...c6 and ...b5) or kingside play challenges White's grip on the center before White's f4-attack gets rolling.",
        setup_fen: "r2q1rk1/pp1bnpbp/2np2p1/4p3/2P1P3/2NP2P1/PP2NPBP/R1BQ1RK1 b - - 2 9",
        search_preset: Some(StructurePreset::Botvinnik),
        green_squares: &[Square::D4, Square::B5],
        gold_squares: &[Square::C6, Square::E5],
        arrows: &[(Square::C6, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["Nd4"],
    },
    StructurePlan {
        family: StructureFamily::Botvinnik,
        side: Color::Black,
        plan_number: 2,
        title: "Reverse kingside counterattack with ...f5",
        summary: "With White's center fixed on c4-d3-e4 and both sides fianchettoed, Black can beat White to the punch on the kingside by tucking the knight on e7 and striking first with ...f7-f5. Challenging White's e4-pawn directly opens the f-file for Black's rook and activates the g7-bishop before White can prepare f4.",
        setup_fen: "r1bq1rk1/ppp1npbp/2np2p1/4p3/2P1P3/2NP2P1/PP2NPBP/R1BQ1RK1 b - - 0 9",
        search_preset: Some(StructurePreset::BotvinnikTriangle),
        green_squares: &[Square::F5, Square::E4],
        gold_squares: &[Square::E5, Square::G7],
        arrows: &[(Square::F7, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["f5"],
    },
    // --- FRENCH (6 plans: 3 White, 3 Black) ---
    StructurePlan {
        family: StructureFamily::French,
        side: Color::White,
        plan_number: 1,
        title: "French Chain: kingside space & f4-f5 storm",
        summary: "In the locked French pawn chain (d4-e5 vs d5-e6), White's pawns point toward the kingside—meaning White has more space there and Black's kingside defenders are cramped. After securing d4, launching f2-f4-f5 attacks the base of Black's kingside shelter, rips open the f-file, and sets up direct mating attacks against Black's king.",
        setup_fen: "r2q1rk1/pp1bbppp/2n1p1n1/2ppP3/3P1P2/2PB1N2/PP1N2PP/R1BQR1K1 w - - 2 11",
        search_preset: Some(StructurePreset::FrenchChain),
        green_squares: &[Square::F5, Square::H7],
        gold_squares: &[Square::D4, Square::E5, Square::F4],
        arrows: &[(Square::F4, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["f5"],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::White,
        plan_number: 2,
        title: "Winawer c3+c4 clamp & knight transfer via d2/g5",
        summary: "When White reinforces the center with c3/c4 and holds e5, Black's pieces often struggle to defend the kingside dark squares. Securing the d4-e5 chain lets White swing pieces toward the kingside—such as Nf3-g5, Bd3, or Qg4—targeting h7 and g7 while Black's queen and knights are committed to the queenside.",
        setup_fen: "r1bq1rk1/pp3ppp/2n1pn2/2ppP3/2PP4/P1PB1N2/5PPP/R1BQ1RK1 w - - 0 9",
        search_preset: Some(StructurePreset::FrenchWinawerC4),
        green_squares: &[Square::G5, Square::E5],
        gold_squares: &[Square::C4, Square::D4],
        arrows: &[(Square::F3, Square::G5), (Square::D1, Square::G4)],
        animated_maneuver: None,
        animated_moves: &["Ng5", "g6", "Qg4"],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::White,
        plan_number: 3,
        title: "Open French active piece play vs isolated/hanging center",
        summary: "Once Black captures ...dxe4 (as in Tarrasch/Rubinstein lines), the locked French chains disappear and the fight shifts to open lines and piece activity. White's goal is rapid, harmonious development (Bf4, Bd3, Re1, Ne5) to exploit the lead in space and put pressure on the c- and e-files before Black untangles the c8-bishop.",
        setup_fen: "r2q1rk1/pp1nbppp/4pn2/2p5/3P4/2PB1N2/PP3PPP/R1BQR1K1 w - - 0 10",
        search_preset: Some(StructurePreset::FrenchTarraschDxE),
        green_squares: &[Square::F4, Square::E5],
        gold_squares: &[Square::D4, Square::D3],
        arrows: &[(Square::C1, Square::F4)],
        animated_maneuver: None,
        animated_moves: &["Bf4"],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::Black,
        plan_number: 1,
        title: "French Chain: undermine e5 with ...f6",
        summary: "Attacking the base of White's chain with ...c5 is Black's first strike; undermining the head of the chain with ...f7-f6 is the second. Critically, the f6-square must be cleared first (e.g., via ...Ng6 or ...Nge7): after ...f6 exf6 ...Rxf6, Black opens the f-file, activates the f8-rook and c8-bishop, and dissolves White's cramping e5-wedge.",
        setup_fen: "r2q1rk1/pp1bbppp/2n1p1n1/2ppP3/3P4/2PB1N2/PP1N1PPP/R1BQR1K1 b - - 12 10",
        search_preset: Some(StructurePreset::FrenchChain),
        green_squares: &[Square::F6, Square::D4],
        gold_squares: &[Square::C5, Square::E5],
        arrows: &[(Square::F7, Square::F6), (Square::C5, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["f6", "exf6", "Rxf6"],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::Black,
        plan_number: 2,
        title: "Winawer ...c5 & ...Qa5/...Na5 target c4/d4",
        summary: "In Winawer structures with doubled c-pawns, White's c4-pawn is a prime static target that cannot be defended by another pawn. Black piles up with ...c5, ...Qa5, ...Na5, and ...Ba6 to tie White's pieces down to c4 and d4—forcing either passive defense or material loss while Black keeps the kingside secure.",
        setup_fen: "r1bq1rk1/p4ppp/1pn1pn2/2ppP3/2PP4/P1P2N2/4BPPP/R1BQ1RK1 b - - 0 9",
        search_preset: Some(StructurePreset::FrenchWinawerC4),
        green_squares: &[Square::A5, Square::C4],
        gold_squares: &[Square::C5, Square::D5],
        arrows: &[(Square::C6, Square::A5), (Square::C8, Square::A6), (Square::A6, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["Na5", "Re1", "Ba6"],
    },
    StructurePlan {
        family: StructureFamily::French,
        side: Color::Black,
        plan_number: 3,
        title: "Open French ...cxd4 & ...Rc8 queenside counterplay",
        summary: "After resolving the central tension with ...dxe4 and ...c5, Black aims to trade ...cxd4 cleanly and seize the open c-file with ...Rc8. This neutralizes White's attacking chances, targets White's queenside pawns (c3/b2), and gives Black active heavy-piece counterplay without leaving any weak dark squares.",
        setup_fen: "r2q1rk1/pp1nbppp/4pn2/2p5/3P4/2PB1N2/PP3PPP/R1BQR1K1 b - - 0 10",
        search_preset: Some(StructurePreset::FrenchTarraschDxE),
        green_squares: &[Square::C8, Square::D4],
        gold_squares: &[Square::C5, Square::E6],
        arrows: &[(Square::C5, Square::D4), (Square::A8, Square::C8)],
        animated_maneuver: None,
        animated_moves: &["cxd4", "cxd4", "Rc8"],
    },
    // --- KING'S INDIAN (6 plans: 3 White, 3 Black) ---
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::White,
        plan_number: 1,
        title: "King's Indian Chain: queenside c4-c5 storm",
        summary: "In the classic locked King's Indian center (White c4-d5-e4 vs Black d6-e5), the pawn chains point in opposite directions: White attacks on the queenside while Black storms the kingside. Pushing c4-c5 breaks open the c-file, targets Black's backward d6-base, and lets White's rooks and knights invade c7 before Black's kingside attack breaks through.",
        setup_fen: "r1bq1rk1/ppp1n1bp/3p1np1/3Pp3/2P1Pp2/2NN1P2/PP1BB1PP/R2Q1RK1 w - - 0 13",
        search_preset: Some(StructurePreset::KingsIndianChain),
        green_squares: &[Square::C5, Square::D6],
        gold_squares: &[Square::C4, Square::D5, Square::E4],
        arrows: &[(Square::C4, Square::C5), (Square::C5, Square::D6)],
        animated_maneuver: None,
        animated_moves: &["c5"],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::White,
        plan_number: 2,
        title: "Vs ...c5 Benoni-KID hybrid: lock & play Nd3-f2/b4",
        summary: "When Black closes the queenside with ...c5, the standard c4-c5 break is no longer available, so White shifts gears. Rerouting Nf3-e1-d3 covers the kingside (preparing f2-f3/Nf2 against ...f5) while simultaneously backing up the b2-b4 queenside lever—creating a slow, controlled squeeze on both wings.",
        setup_fen: "r1bq1rk1/pp1n1pbp/3p1np1/2pPp3/2P1P3/2N1BN2/PP2BPPP/R2Q1RK1 w - - 0 10",
        search_preset: Some(StructurePreset::KingsIndianC5Chain),
        green_squares: &[Square::B4, Square::E1],
        gold_squares: &[Square::C4, Square::D5],
        arrows: &[(Square::F3, Square::E1), (Square::E1, Square::D3), (Square::B2, Square::B4)],
        animated_maneuver: None,
        animated_moves: &["Ne1", "Ne8", "Nd3", "f5", "b4"],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::White,
        plan_number: 3,
        title: "KID Exchange: d5 outpost domination",
        summary: "When White exchanges dxe5 in the King's Indian, the game becomes a positional battle over the d-file and the d5-outpost. Because Black's c-pawn is still on c7 (or missing from c6), d5 is a glaring hole: White plays Bg5 (pinning/trading the f6-defender) and Nd5 to establish a lasting positional bind.",
        setup_fen: "r1bq1rk1/ppp2pbp/2n2np1/4p3/2P1P3/2N2N2/PP2BPPP/R1BQ1RK1 w - - 0 8",
        search_preset: Some(StructurePreset::KingsIndianExchange),
        green_squares: &[Square::D5],
        gold_squares: &[Square::C4, Square::E4],
        arrows: &[(Square::C1, Square::G5), (Square::G5, Square::F6), (Square::C3, Square::D5)],
        animated_maneuver: None,
        animated_moves: &["Bg5", "h6", "Bxf6", "Bxf6", "Nd5"],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::Black,
        plan_number: 1,
        title: "King's Indian Chain: kingside ...f5 attack",
        summary: "The signature King's Indian counterattack: with the center locked by d5/e5, Black moves the f6-knight (to e8 or d7) and throws ...f7-f5 at the base of White's chain. Follow-ups like ...f4, ...g5, ...Nf6-g4, and ...g4-g3 turn the kingside into a pawn-storm race aimed straight at White's castled king.",
        setup_fen: "r1bq1rk1/pppnnpbp/3p2p1/3Pp3/2P1P3/2N1B3/PP2BPPP/R2QNRK1 b - - 4 10",
        search_preset: Some(StructurePreset::KingsIndianChain),
        green_squares: &[Square::F5, Square::F4],
        gold_squares: &[Square::D6, Square::E5, Square::G6],
        arrows: &[(Square::F7, Square::F5), (Square::F5, Square::F4), (Square::G6, Square::G5)],
        animated_maneuver: None,
        animated_moves: &["f5", "f3", "f4", "Bf2", "g5"],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::Black,
        plan_number: 2,
        title: "Symmetrical ...c5 Benoni break: ...Ne8 + ...f5",
        summary: "By playing ...c5 first, Black slows down White's queenside c5-break and locks up that wing, buying precious time for kingside play. Retreating ...Ne8 clears the f-pawn and unleashes the g7-bishop, setting up the thematic ...f7-f5 strike to attack White's e4-base and open kingside lines.",
        setup_fen: "r1bq1rk1/pp1n1pbp/3p1np1/2pPp3/2P1P3/2N1BN2/PP2BPPP/R2Q1RK1 b - - 0 10",
        search_preset: Some(StructurePreset::KingsIndianC5Chain),
        green_squares: &[Square::E8, Square::F5],
        gold_squares: &[Square::C5, Square::D6],
        arrows: &[(Square::F6, Square::E8), (Square::F7, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["Ne8", "Nd2", "f5"],
    },
    StructurePlan {
        family: StructureFamily::KingsIndian,
        side: Color::Black,
        plan_number: 3,
        title: "KID Exchange: ...Nd4 outpost & d4 counterplay",
        summary: "In the KID Exchange structure, both sides have a central outpost—d5 for White and d4 for Black. Jumping into d4 immediately with ...Nc6-d4 (often followed by ...c6 to kick any White piece off d5, or ...Nc5 targeting e4) gives Black active piece play and neutralizes White's spatial edge.",
        setup_fen: "r1bq1rk1/ppp2pbp/2n2np1/4p3/2P1P3/2N1BN2/PP2BPPP/R2Q1RK1 b - - 0 8",
        search_preset: Some(StructurePreset::KingsIndianExchange),
        green_squares: &[Square::D4],
        gold_squares: &[Square::E5, Square::G7],
        arrows: &[(Square::C6, Square::D4)],
        animated_maneuver: None,
        animated_moves: &["Nd4"],
    },
    // --- BENONI (6 plans: 3 White, 3 Black) ---
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::White,
        plan_number: 1,
        title: "Benoni central breakthrough with e4-e5",
        summary: "In the Modern Benoni, White owns a powerful 4-vs-3 central/kingside majority while Black has a backward d6-pawn. Coordinating f4, Nf3, Bd3, and Re1 to launch e4-e5 blasts open the center, shatters Black's d6-anchor, and unleashes White's pieces against Black's king before Black's queenside pawns get moving.",
        setup_fen: "r1bq1rk1/1p1n1pbp/p2p1np1/2pP4/4PP2/2NB1N2/PP4PP/R1BQR1K1 w - - 2 13",
        search_preset: Some(StructurePreset::BenoniStructure),
        green_squares: &[Square::E5, Square::D6],
        gold_squares: &[Square::D5, Square::E4],
        arrows: &[(Square::E4, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["e5"],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::White,
        plan_number: 2,
        title: "Vs Benko Gambit: consolidate & prepare e4-e5",
        summary: "Having accepted the Benko Gambit pawn, White must survive Black's relentless pressure down the open a- and b-files without giving back structural concessions. Consolidating with Qc2, a3, and Rb1 keeps b2 and the queenside safe, allowing White to eventually push e4-e5 and convert the extra central material.",
        setup_fen: "r1bq1rk1/3n1pbp/3p1np1/2pP4/4P3/P1N2N2/4BPPP/R1BQ1RK1 w - - 0 11",
        search_preset: Some(StructurePreset::BenkoGambit),
        green_squares: &[Square::C2, Square::E5],
        gold_squares: &[Square::D5, Square::E4],
        arrows: &[(Square::D1, Square::C2), (Square::E4, Square::E5)],
        animated_maneuver: None,
        animated_moves: &["Qc2"],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::White,
        plan_number: 3,
        title: "Czech Benoni queenside expansion (b2-b4)",
        summary: "Against the Czech Benoni's locked c5-d6-e5 wedge, Black avoids the weak d6-pawn of the Modern Benoni—at the cost of severe cramp. White keeps Black's ...f5 in check (often via Nf3-e1-d3) and prepares either the b2-b4 queenside break to pry open files or a kingside f4 expansion.",
        setup_fen: "r1bq1rk1/pp1nbppp/3p1n2/2pPp3/2P1P3/2N2N2/PP2BPPP/R1BQ1RK1 w - - 0 9",
        search_preset: Some(StructurePreset::CzechBenoni),
        green_squares: &[Square::B4, Square::F4],
        gold_squares: &[Square::C4, Square::D5],
        arrows: &[(Square::F3, Square::E1), (Square::E1, Square::D3), (Square::B2, Square::B4)],
        animated_maneuver: None,
        animated_moves: &["Ne1", "Ne8", "Nd3", "f5", "b4"],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::Black,
        plan_number: 1,
        title: "Benoni queenside ...a6 + ...b5 majority push",
        summary: "Black's big long-term asset in the Benoni is the 3-vs-2 queenside pawn majority, powerfully backed by the g7-bishop slicing down the long dark diagonal. Preparing ...a6 and ...b7-b5 creates an outside passed pawn, undermines White's c4/b3 squares, and distracts White's pieces away from the e4-e5 breakthrough.",
        setup_fen: "r1bq1rk1/1p1n1pbp/p2p1np1/2pP4/4P3/2N2N2/PP2BPPP/R1BQ1RK1 b - - 0 11",
        search_preset: Some(StructurePreset::BenoniStructure),
        green_squares: &[Square::B5, Square::C4],
        gold_squares: &[Square::A6, Square::C5, Square::D6],
        arrows: &[(Square::B7, Square::B5)],
        animated_maneuver: None,
        animated_moves: &["b5"],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::Black,
        plan_number: 2,
        title: "Benko queenside piece pressure (...Qa5 & ...Rfb8)",
        summary: "In the Benko Gambit, Black sacrifices a pawn for permanent, effortless pressure down the open a- and b-files—even deep into the endgame. Deploying ...Qa5, ...Ba6, and doubled rooks on a8/b8 pins down White's b2- and a3-pawns, ties White's minor pieces to passive defense, and lets the g7-bishop dominate the dark squares.",
        setup_fen: "r2q1rk1/3n1pbp/b2p1np1/2pP4/4P3/P1N2N2/4BPPP/R1BQ1RK1 b - - 0 11",
        search_preset: Some(StructurePreset::BenkoGambit),
        green_squares: &[Square::A5, Square::B2],
        gold_squares: &[Square::G7, Square::C5],
        arrows: &[(Square::D8, Square::A5), (Square::F8, Square::B8)],
        animated_maneuver: None,
        animated_moves: &["Qa5", "Bd2", "Rfb8"],
    },
    StructurePlan {
        family: StructureFamily::Benoni,
        side: Color::Black,
        plan_number: 3,
        title: "Czech Benoni kingside counterplay (...Ne8 & ...f5)",
        summary: "Because the Czech Benoni locks the center completely with ...c5 and ...e5, Black doesn't fear an immediate e4-e5 breakthrough and instead seeks active wing play. Tucking the knight via ...Ne8 (or ...Nh7) clears the way for ...f7-f5—challenging White's e4-pawn and fighting for the initiative on the kingside.",
        setup_fen: "r1bq1rk1/pp1nbppp/3p1n2/2pPp3/2P1P3/2N2N2/PP2BPPP/R1BQ1RK1 b - - 0 9",
        search_preset: Some(StructurePreset::CzechBenoni),
        green_squares: &[Square::E8, Square::F5],
        gold_squares: &[Square::C5, Square::E5],
        arrows: &[(Square::F6, Square::E8), (Square::F7, Square::F5)],
        animated_maneuver: None,
        animated_moves: &["Ne8", "Ne1", "f5"],
    },
    // --- NIMZO DOUBLED C-PAWNS (4 plans: 2 White, 2 Black) ---
    StructurePlan {
        family: StructureFamily::NimzoDoubledC,
        side: Color::White,
        plan_number: 1,
        title: "Nimzo doubled c-pawns: f3 + e4 central roller",
        summary: "In exchange for accepting doubled c-pawns (c3+c4), White wins the bishop pair and an extra central pawn ready to build a massive center. Preparing f2-f3 and e3-e4 sets the central pawns rolling, opens diagonals for both bishops, and creates a crushing kingside attack before Black can exploit the static c4-weakness.",
        setup_fen: "r1bq1rk1/pp1n1ppp/2p1pn2/3p4/2PP4/2PBP3/P3NPPP/R1BQ1RK1 w - - 0 10",
        search_preset: Some(StructurePreset::NimzoDoubledCPawns),
        green_squares: &[Square::E4, Square::F3],
        gold_squares: &[Square::C3, Square::C4, Square::D4],
        arrows: &[(Square::F2, Square::F3), (Square::E3, Square::E4)],
        animated_maneuver: None,
        animated_moves: &["f3", "Re8", "e4"],
    },
    StructurePlan {
        family: StructureFamily::NimzoDoubledC,
        side: Color::White,
        plan_number: 2,
        title: "Nimzo bishop pair & c4-c5 dissolution/initiative",
        summary: "White's doubled c4-pawn is only weak if Black manages to blockade it permanently; if White can dissolve it (via cxd5 at a good moment) or build a direct kingside attack with Qc2 and Bd3 aiming at h7, the bishop pair becomes decisive. Keeping the position dynamic and fluid prevents Black from ever settling into a static blockade.",
        setup_fen: "r1bq1rk1/pp1n1ppp/2p1pn2/3p4/2PP4/2PBPN2/P4PPP/R1BQ1RK1 w - - 0 10",
        search_preset: Some(StructurePreset::NimzoDoubledCPawns),
        green_squares: &[Square::C2, Square::H7],
        gold_squares: &[Square::D3, Square::C4],
        arrows: &[(Square::D1, Square::C2), (Square::D3, Square::H7)],
        animated_maneuver: None,
        animated_moves: &["Qc2", "h6", "cxd5", "exd5"],
    },
    StructurePlan {
        family: StructureFamily::NimzoDoubledC,
        side: Color::Black,
        plan_number: 1,
        title: "Blockade doubled c-pawns with ...Ba6 & ...Na5",
        summary: "Nimzowitsch's textbook strategy against the Sämisch/Rubinstein doubled c-pawns: freeze the c4-pawn so White can never dissolve it, then pile attackers onto it. Playing ...b6, ...Ba6, ...Rc8, and ...Na5 focuses relentless pressure on c4, tying White's pieces to passive defense and often winning the pawn outright.",
        setup_fen: "r1bq1rk1/p1p2ppp/1pn1pn2/3p4/2PP4/2PBPN2/P4PPP/R1BQ1RK1 b - - 0 10",
        search_preset: Some(StructurePreset::NimzoDoubledCPawns),
        green_squares: &[Square::A6, Square::C4],
        gold_squares: &[Square::C3, Square::C4],
        arrows: &[(Square::C8, Square::A6), (Square::C6, Square::A5), (Square::A5, Square::C4)],
        animated_maneuver: None,
        animated_moves: &["Ba6", "Qe2", "Na5"],
    },
    StructurePlan {
        family: StructureFamily::NimzoDoubledC,
        side: Color::Black,
        plan_number: 2,
        title: "Fix c4 with ...c5 and double rooks on the c-file",
        summary: "When Black strikes with ...c7-c5 (and locks the center or fixes c4), White's front c4-pawn becomes stranded and backward while the c-file opens for Black's heavy pieces. Combining ...Qc7, ...Rfc8, and ...Ba6 targets c4 from every angle, neutralizing White's bishop pair by keeping the position closed and static.",
        setup_fen: "r2q1rk1/pp1n1ppp/b3pn2/2pp4/2PP4/2PBPN2/P4PPP/R1BQ1RK1 b - - 0 10",
        search_preset: Some(StructurePreset::NimzoDoubledCPawns),
        green_squares: &[Square::C5, Square::C4],
        gold_squares: &[Square::C3, Square::C4],
        arrows: &[(Square::A8, Square::C8), (Square::D8, Square::C7)],
        animated_maneuver: None,
        animated_moves: &["Rc8", "Qe2", "Qc7"],
    },
];

/// Return all White or Black plans belonging to a [`StructureFamily`].
#[must_use]
pub fn plans_for_family(family: StructureFamily) -> Vec<&'static StructurePlan> {
    PLANS.iter().filter(|p| p.family == family).collect()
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
        for san_str in plan.animated_moves {
            let mover_color = cur.turn();
            let Ok(mv) = San::Raw((*san_str).to_string()).to_move(&cur) else {
                continue;
            };
            let captured = cur
                .board()
                .piece_at(mv.to())
                .filter(|p| p.color != mover_color);
            cur = cur.play_unchecked(mv);
            if mover_color == plan.side {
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
            if base.matches_oriented(pos, false) {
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
        .find(|p| p.search_preset == Some(preset))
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
    fn every_structure_plan_has_valid_balanced_fen_legal_moves_and_matches_its_preset() {
        for fam in StructureFamily::ALL {
            let plans = plans_for_family(fam);
            let white_count = plans.iter().filter(|p| p.side == Color::White).count();
            let black_count = plans.iter().filter(|p| p.side == Color::Black).count();
            assert!(
                white_count >= 2 && black_count >= 2,
                "family {fam:?} must have at least 2 White and 2 Black plans (got {white_count}W/{black_count}B)"
            );
            for plan in plans {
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

                let mut candidate_positions = vec![pos.clone()];
                assert!(
                    !plan.animated_moves.is_empty(),
                    "plan '{}' must use real legal animated_moves (not teleporting maneuver)",
                    plan.title
                );
                if !plan.animated_moves.is_empty() {
                    assert_eq!(
                        pos.turn(),
                        plan.side,
                        "setup_fen turn must match plan.side for '{}'",
                        plan.title
                    );
                    let mut cur = pos.clone();
                    for san_str in plan.animated_moves {
                        let san = San::Raw((*san_str).to_string());
                        let mv = san.to_move(&cur).unwrap_or_else(|e| {
                            panic!("illegal move '{san_str}' in '{}': {e}", plan.title)
                        });
                        if san_str.contains('x') {
                            assert!(
                                matches!(
                                    mv,
                                    crate::chess::Move::Normal {
                                        capture: Some(_),
                                        ..
                                    } | crate::chess::Move::EnPassant { .. }
                                ),
                                "SAN '{san_str}' in '{}' contains 'x' but is not a capture",
                                plan.title
                            );
                        }
                        cur = cur.play_unchecked(mv);
                        candidate_positions.push(cur.clone());
                    }
                }

                if let Some(m) = plan.animated_maneuver {
                    assert!(
                        !m.waypoints.is_empty(),
                        "empty waypoints for {}",
                        plan.title
                    );
                    assert_eq!(
                        pos.board().piece_at(m.waypoints[0]),
                        Some(m.piece),
                        "starting square {:?} missing {:?} in {}",
                        m.waypoints[0],
                        m.piece,
                        plan.title
                    );
                    for &wp in &m.waypoints[1..] {
                        assert_eq!(
                            pos.board().piece_at(wp),
                            None,
                            "waypoint {wp} is unexpectedly occupied in {}",
                            plan.title
                        );
                    }
                    let dest = *m.waypoints.last().unwrap();
                    if dest != m.waypoints[0] {
                        let mut setup = pos.to_setup(crate::chess::EnPassantMode::Legal);
                        setup.board.remove_piece_at(m.waypoints[0]);
                        setup.board.set_piece_at(dest, m.piece);
                        if let Ok(relocated) =
                            Chess::from_setup(setup, crate::chess::CastlingMode::Standard)
                        {
                            candidate_positions.push(relocated);
                        }
                    }
                }

                if let Some(preset) = plan.search_preset {
                    let comp = preset.to_query().compile();
                    assert!(
                        candidate_positions.iter().any(|p| comp.matches_position(p)),
                        "setup_fen (and its animated result) for '{}' does not match preset {preset:?}",
                        plan.title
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
                        "setup_fen (and its animated result) for '{}' does not match exported pattern of {preset:?}",
                        plan.title
                    );
                }
            }
        }
    }

    #[test]
    fn boleslavsky_d5_plan_has_bxf6_bxf6_nd5_and_french_f6_is_clear() {
        let sicilian = plans_for_family(StructureFamily::Sicilian);
        let d5_plan = sicilian
            .iter()
            .find(|p| p.search_preset == Some(StructurePreset::Boleslavsky))
            .expect("Boleslavsky d5 plan present");
        assert_eq!(d5_plan.animated_moves, &["Bxf6", "Bxf6", "Nd5"]);

        let french_fam = plans_for_family(StructureFamily::French);
        let french = french_fam
            .iter()
            .find(|p| {
                p.side == Color::Black && p.search_preset == Some(StructurePreset::FrenchChain)
            })
            .expect("French Black plan present");
        let pos: Chess = french
            .setup_fen
            .parse::<Fen>()
            .unwrap()
            .into_position(crate::chess::CastlingMode::Standard)
            .unwrap();
        assert_eq!(pos.board().piece_at(Square::F6), None);
        assert_eq!(french.animated_moves, &["f6", "exf6", "Rxf6"]);
    }

    #[test]
    fn maroczy_black_plan3_captures_knight_and_plan4_regroups_qa5_rfc8() {
        let maroczy = plans_for_family(StructureFamily::Maroczy);
        let plan3 = maroczy
            .iter()
            .find(|p| p.side == Color::Black && p.plan_number == 3)
            .expect("Maroczy Black Plan 3 present");
        let pos3: Chess = plan3
            .setup_fen
            .parse::<Fen>()
            .unwrap()
            .into_position(crate::chess::CastlingMode::Standard)
            .unwrap();
        assert_eq!(pos3.board().piece_at(Square::D4), Some(WN));
        assert_eq!(plan3.animated_moves, &["Nxd4", "Bxd4"]);

        let plan4 = maroczy
            .iter()
            .find(|p| p.side == Color::Black && p.plan_number == 4)
            .expect("Maroczy Black Plan 4 present");
        assert!(plan4.title.contains("Qa5") && plan4.title.contains("Rfc8"));
        assert_eq!(plan4.animated_moves, &["Qa5", "Rfd1", "Rfc8"]);
        let mut cur: Chess = plan4
            .setup_fen
            .parse::<Fen>()
            .unwrap()
            .into_position(crate::chess::CastlingMode::Standard)
            .unwrap();
        for san_str in plan4.animated_moves {
            let mv = San::Raw((*san_str).to_string()).to_move(&cur).unwrap();
            cur = cur.play_unchecked(mv);
        }
        assert_eq!(cur.board().piece_at(Square::A5), Some(BQ));
        assert_eq!(cur.board().piece_at(Square::C8), Some(BR));
    }

    #[test]
    fn plan_search_spec_builds_stages_for_all_plans() {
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
    fn key_plan_demonstrations_match_their_text() {
        let stonewall_ne5 = find_plan(PlanId {
            family: StructureFamily::Stonewall,
            side: Color::White,
            plan_number: 2,
        })
        .expect("Stonewall White Plan 2");
        assert_eq!(
            stonewall_ne5.animated_moves,
            &["Ne5", "Qc7", "Ndf3", "Nxe5", "Nxe5"]
        );

        let carlsbad_c5 = find_plan(PlanId {
            family: StructureFamily::Carlsbad,
            side: Color::White,
            plan_number: 4,
        })
        .expect("Carlsbad White Plan 4");
        assert_eq!(
            carlsbad_c5.animated_moves,
            &["axb5", "cxb5", "Nb3", "Bd7", "Nc5"]
        );

        let nimzo_roller = find_plan(PlanId {
            family: StructureFamily::NimzoDoubledC,
            side: Color::White,
            plan_number: 1,
        })
        .expect("Nimzo White Plan 1");
        assert_eq!(nimzo_roller.animated_moves, &["f3", "Re8", "e4"]);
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

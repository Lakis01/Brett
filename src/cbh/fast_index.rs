//! Zero-allocation mainline move streamer for classic CBH (`.cbg` / `.cbj`).
//!
//! Unlike [`super::moves::decode_moves`], which constructs a full [`crate::domain::Game`]
//! AST with variations, comments, and annotations, this module decodes only the
//! mainline moves directly on a stack-allocated [`Chess`] position, emitting
//! `(position_key, move_code)` pairs to a caller-supplied closure.

use anyhow::{Context, Result, bail};

use super::moves::{PieceLists, from_stored_square, square};
use super::tables;
use crate::chess::{CastlingSide, Chess, Color, Move, Position, Role, Square};
use crate::position::encode_move;

enum WalkOutput<'a, F: ?Sized> {
    Moves(&'a mut F),
    Positions(&'a mut dyn FnMut(u32, &Chess) -> bool),
}

/// Stream mainline moves from a raw CBH move stream without allocating game trees.
///
/// Calls `consumer(position_key, move_code)` for each mainline move up to `max_plies`.
pub fn stream_cbh_mainline<F>(
    start_pos: &Chess,
    mode: u8,
    stream: &[u8],
    chess960: bool,
    max_plies: u32,
    consumer: &mut F,
) -> Result<()>
where
    F: FnMut(u64, u32) + ?Sized,
{
    let (table, pre, simple) = match mode {
        0 => (&tables::MODE_0, true, false),
        4 => (&tables::MODE_4, false, false),
        5 => (&tables::MODE_5, false, true),
        10 => (&tables::MODE_10, false, false),
        other => bail!("move encoding mode {other} is not supported"),
    };
    let pieces = PieceLists::scan(start_pos).context("scanning start position")?;
    let mut walker = FastMainlineWalker {
        table,
        pre,
        simple,
        chess960,
        pieces,
        current_pos: start_pos.clone(),
        total: 0,
        plies: 0,
        max_plies,
        ended: false,
        output: WalkOutput::Moves(consumer),
    };
    walker.walk(stream)
}

/// Stream mainline board positions (`ply = 0..=max_ply`) from a raw CBH move
/// stream without allocating a `Game` AST or SAN strings, stopping early as soon
/// as `visitor` returns `false`.
pub fn scan_cbh_mainline_positions<F>(
    start_pos: &Chess,
    mode: u8,
    stream: &[u8],
    chess960: bool,
    max_ply: u32,
    visitor: &mut F,
) -> Result<()>
where
    F: FnMut(u32, &Chess) -> bool + ?Sized,
{
    let (table, pre, simple) = match mode {
        0 => (&tables::MODE_0, true, false),
        4 => (&tables::MODE_4, false, false),
        5 => (&tables::MODE_5, false, true),
        10 => (&tables::MODE_10, false, false),
        other => bail!("move encoding mode {other} is not supported"),
    };
    let mut visited = visitor;
    if !visited(0, start_pos) || max_ply == 0 {
        return Ok(());
    }
    let pieces = PieceLists::scan(start_pos).context("scanning start position")?;
    let mut walker = FastMainlineWalker::<fn(u64, u32)> {
        table,
        pre,
        simple,
        chess960,
        pieces,
        current_pos: start_pos.clone(),
        total: 0,
        plies: 0,
        max_plies: max_ply,
        ended: false,
        output: WalkOutput::Positions(&mut visited),
    };
    walker.walk(stream)
}

struct FastMainlineWalker<'a, F: ?Sized> {
    table: &'static [u8; 256],
    pre: bool,
    simple: bool,
    chess960: bool,
    pieces: PieceLists,
    current_pos: Chess,
    total: u32,
    plies: u32,
    max_plies: u32,
    ended: bool,
    output: WalkOutput<'a, F>,
}

impl<F: ?Sized + FnMut(u64, u32)> FastMainlineWalker<'_, F> {
    fn walk(&mut self, stream: &[u8]) -> Result<()> {
        if self.simple {
            self.simple_stream(stream)
        } else {
            self.compact_stream(stream)
        }
    }

    fn translate(&self, byte: u8) -> u8 {
        let n = self.total as u8;
        if self.pre {
            self.table[byte.wrapping_sub(n) as usize]
        } else {
            self.table[byte as usize].wrapping_sub(n)
        }
    }

    fn compact_stream(&mut self, stream: &[u8]) -> Result<()> {
        let mut i = 0usize;
        while i < stream.len() {
            let value = self.translate(stream[i]);
            i += 1;
            if value == 236 {
                continue;
            }
            if self.ended {
                break;
            }
            match value {
                // In CBH, 254 marks that the following move is a branch point with siblings
                // visited later. On the mainline, we simply continue forward.
                254 => {}
                // In CBH, 255 marks the leaf of the current line. The first line in the stream
                // is the mainline, so the first 255 terminates the mainline.
                255 => {
                    self.ended = true;
                    break;
                }
                235 => {
                    let pair = stream
                        .get(i..i + 2)
                        .context("a two-byte move runs past the record")?;
                    let word = u16::from(self.translate(pair[0])) << 8
                        | u16::from(self.translate(pair[1]));
                    i += 2;
                    match self.by_squares(word, self.chess960)? {
                        Some(mv) => self.play(mv, word)?,
                        None => self.play_null()?,
                    }
                }
                237..=253 => bail!("code {value} is not used"),
                0 => self.play_null()?,
                code => {
                    let mv = self.by_code(code)?;
                    self.play(mv, u16::from(code))?;
                }
            }
        }
        Ok(())
    }

    fn simple_stream(&mut self, stream: &[u8]) -> Result<()> {
        let pairs = stream.len() / 2;
        for index in 0..pairs {
            if self.ended {
                break;
            }
            let pair = &stream[index * 2..index * 2 + 2];
            let word = u16::from(self.translate(pair[0])) << 8 | u16::from(self.translate(pair[1]));
            match self.by_squares(word & 0x3fff, false)? {
                Some(mv) => self.play(mv, word)?,
                None => self.play_null()?,
            }
            if word & 0x4000 != 0 {
                // Leaf of the mainline line reached
                self.ended = true;
                break;
            }
        }
        Ok(())
    }

    fn play(&mut self, mv: Move, code: u16) -> Result<()> {
        if self.total >= 100_000 {
            bail!("move stream is implausibly long");
        }

        let before = self.current_pos.clone();
        let after = before.clone().play(mv).map_err(|_| {
            anyhow::anyhow!(
                "illegal move {} (word {code:#06x}) at ply {}",
                mv,
                self.total + 1
            )
        })?;
        match &mut self.output {
            WalkOutput::Moves(consumer) => {
                let key = before.position_hash();
                if let Some(move_code) = encode_move(mv) {
                    consumer(key, move_code);
                }
                self.plies += 1;
                self.current_pos = after;
                if self.plies >= self.max_plies {
                    self.ended = true;
                }
            }
            WalkOutput::Positions(visitor) => {
                self.plies += 1;
                self.current_pos = after;
                if !visitor(self.plies, &self.current_pos) || self.plies >= self.max_plies {
                    self.ended = true;
                }
            }
        }
        self.pieces
            .update(&before, mv)
            .with_context(|| format!("piece list at ply {}", self.total + 1))?;
        self.total += 1;
        Ok(())
    }

    fn play_null(&mut self) -> Result<()> {
        if self.total >= 100_000 {
            bail!("move stream is implausibly long");
        }
        self.current_pos = self
            .current_pos
            .play_null_move()
            .context("null move leaves the side to move in check")?;
        self.total += 1;
        if let WalkOutput::Positions(visitor) = &mut self.output {
            self.plies += 1;
            if !visitor(self.plies, &self.current_pos) || self.plies >= self.max_plies {
                self.ended = true;
            }
        } else if self.plies >= self.max_plies {
            self.ended = true;
        }
        Ok(())
    }

    fn by_code(&mut self, code: u8) -> Result<Move> {
        const KING: [(i8, i8); 8] = [
            (0, 1),
            (1, 1),
            (1, 0),
            (1, -1),
            (0, -1),
            (-1, -1),
            (-1, 0),
            (-1, 1),
        ];
        const KNIGHT: [(i8, i8); 8] = [
            (2, 1),
            (1, 2),
            (-1, 2),
            (-2, 1),
            (-2, -1),
            (-1, -2),
            (1, -2),
            (2, -1),
        ];
        const Q: [(i8, i8); 4] = [(0, 1), (1, 0), (1, 1), (1, -1)];
        const R: [(i8, i8); 2] = [(0, 1), (1, 0)];
        const B: [(i8, i8); 2] = [(1, 1), (1, -1)];
        let us = self.current_pos.turn();
        let line = |k: u8, dirs: &[(i8, i8)]| {
            let (file_delta, rank_delta) = dirs[(k / 7) as usize];
            let steps = (k % 7 + 1) as i8;
            (file_delta * steps, rank_delta * steps)
        };
        let (kind_idx, index, delta) = match code {
            1..=8 => {
                let from = self
                    .current_pos
                    .board()
                    .king_of(us)
                    .context("one-byte king move without a king")?;
                let (df, dr) = KING[(code - 1) as usize];
                return self.ordinary(from, super::moves::step(from, df, dr), None, u16::from(code));
            }
            9 => return self.castle(us, true, u16::from(code)),
            10 => return self.castle(us, false, u16::from(code)),
            11..=38 => (0, 0, line(code - 11, &Q)),
            39..=52 => (1, 0, line(code - 39, &R)),
            53..=66 => (1, 1, line(code - 53, &R)),
            67..=80 => (2, 0, line(code - 67, &B)),
            81..=94 => (2, 1, line(code - 81, &B)),
            95..=102 => (3, 0, KNIGHT[(code - 95) as usize]),
            103..=110 => (3, 1, KNIGHT[(code - 103) as usize]),
            111..=142 => {
                let (pawn, how) = ((code - 111) / 4, (code - 111) % 4);
                let from = self
                    .pieces
                    .pawn(us, pawn.into())
                    .with_context(|| format!("no pawn number {pawn} for {us:?}"))?;
                let forward: i8 = if us == Color::White { 1 } else { -1 };
                let (df, dr) = [
                    (0, forward),
                    (0, 2 * forward),
                    (forward, forward),
                    (-forward, forward),
                ][how as usize];
                let to = super::moves::step(from, df, dr);
                if to.rank().to_u32() == 0 || to.rank().to_u32() == 7 {
                    bail!("a promotion in a one-byte move");
                }
                return self.ordinary(from, to, None, u16::from(code));
            }
            143..=170 => (0, 1, line(code - 143, &Q)),
            171..=198 => (0, 2, line(code - 171, &Q)),
            199..=212 => (1, 2, line(code - 199, &R)),
            213..=226 => (2, 2, line(code - 213, &B)),
            227..=234 => (3, 2, KNIGHT[(code - 227) as usize]),
            _ => bail!("code {code} is not a move"),
        };
        let from = self
            .pieces
            .kind(us, kind_idx, index)
            .with_context(|| format!("no piece kind {kind_idx} number {}", index + 1))?;
        let to = super::moves::step(from, delta.0, delta.1);
        self.ordinary(from, to, None, u16::from(code))
    }

    fn by_squares(&mut self, word: u16, chess960: bool) -> Result<Option<Move>> {
        let from_cb = (word & 63) as u8;
        let to_cb = (word >> 6 & 63) as u8;
        let from = from_stored_square(from_cb);
        let to = from_stored_square(to_cb);
        let us = self.current_pos.turn();
        let back = if us == Color::White { 0 } else { 7 };
        if from_cb == to_cb {
            if word & 0x0fff == 0 {
                return Ok(None);
            }
            if chess960 && to.rank().to_u32() == u32::from(back) && to.file().to_u32() == 6 {
                return self.castle(us, true, word).map(Some);
            }
            if chess960 && to.rank().to_u32() == u32::from(back) && to.file().to_u32() == 2 {
                return self.castle(us, false, word).map(Some);
            }
            bail!("a move from {from} to itself");
        }
        let castling = !chess960
            && from == square(4, back)
            && to.rank().to_u32() == u32::from(back)
            && self
                .current_pos
                .board()
                .piece_at(from)
                .is_some_and(|piece| piece.color == us && piece.role == Role::King);
        if castling && to.file().to_u32() == 6 {
            return self.castle(us, true, word).map(Some);
        }
        if castling && to.file().to_u32() == 2 {
            return self.castle(us, false, word).map(Some);
        }
        let piece = self
            .current_pos
            .board()
            .piece_at(from)
            .with_context(|| format!("no piece on {from}"))?;
        if piece.color != us {
            bail!("move starts from an opponent piece on {from}");
        }
        let promotion = if piece.role == Role::Pawn
            && (to.rank().to_u32() == 0 || to.rank().to_u32() == 7)
        {
            Some([Role::Queen, Role::Rook, Role::Bishop, Role::Knight][(word >> 12 & 3) as usize])
        } else {
            None
        };
        self.ordinary(from, to, promotion, word).map(Some)
    }

    fn ordinary(
        &self,
        from: Square,
        to: Square,
        promotion: Option<Role>,
        word: u16,
    ) -> Result<Move> {
        let piece = self
            .current_pos
            .board()
            .piece_at(from)
            .with_context(|| format!("no piece on {from} (word {word:#06x})"))?;
        if piece.color != self.current_pos.turn() {
            bail!("move starts from an opponent piece on {from} (word {word:#06x})");
        }
        if self.current_pos.us().contains(to) {
            bail!("the move {from}-{to} lands on a piece of the side to move (word {word:#06x})");
        }
        let mv = if piece.role == Role::Pawn && Some(to) == self.current_pos.maybe_ep_square() {
            Move::EnPassant { from, to }
        } else {
            Move::Normal {
                role: piece.role,
                from,
                capture: self
                    .current_pos
                    .board()
                    .piece_at(to)
                    .map(|piece| piece.role),
                to,
                promotion,
            }
        };
        Ok(mv)
    }

    fn castle(&self, us: Color, kingside: bool, word: u16) -> Result<Move> {
        let side = if kingside {
            CastlingSide::KingSide
        } else {
            CastlingSide::QueenSide
        };
        let king = self
            .current_pos
            .board()
            .king_of(us)
            .context("castling without a king")?;
        let rook = self
            .current_pos
            .castles()
            .rook(us, side)
            .with_context(|| format!("castling ({word:#06x}) without the right"))?;
        Ok(Move::Castle { king, rook })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Game;

    fn cb_square(square: &str) -> u8 {
        let bytes = square.as_bytes();
        (bytes[0] - b'a') * 8 + (bytes[1] - b'1')
    }

    fn move_word(from: &str, to: &str, promotion: u16) -> u16 {
        u16::from(cb_square(from)) | (u16::from(cb_square(to)) << 6) | (promotion << 12)
    }

    struct Compact {
        table: &'static [u8; 256],
        pre: bool,
        stream: Vec<u8>,
        ply: u32,
    }

    impl Compact {
        fn new(table: &'static [u8; 256], pre: bool) -> Self {
            Self {
                table,
                pre,
                stream: Vec::new(),
                ply: 0,
            }
        }

        fn encoded(&self, canonical: u8) -> u8 {
            let ply = self.ply as u8;
            for stored in 0u16..=255 {
                let index = stored as u8;
                let value = if self.pre {
                    self.table[index.wrapping_sub(ply) as usize]
                } else {
                    self.table[index as usize].wrapping_sub(ply)
                };
                if value == canonical {
                    return index;
                }
            }
            panic!("canonical byte {canonical} absent from table");
        }

        fn code(&mut self, canonical: u8) {
            let byte = self.encoded(canonical);
            self.stream.push(byte);
        }

        fn byte(&mut self, canonical: u8) {
            self.code(canonical);
        }

        fn mv(&mut self, from: &str, to: &str) {
            self.two_byte(move_word(from, to, 0));
        }

        fn two_byte(&mut self, word: u16) {
            self.code(235);
            self.byte((word >> 8) as u8);
            self.byte(word as u8);
            self.ply += 1;
        }

        fn start_variation(&mut self) {
            self.code(254);
        }

        fn end_line(&mut self) {
            self.code(255);
        }

        fn finish(mut self) -> Vec<u8> {
            self.end_line();
            self.stream
        }
    }

    #[test]
    fn stream_cbh_mainline_matches_decode_moves_on_compact_game() {
        let mut compact = Compact::new(&tables::MODE_0, true);
        compact.mv("e2", "e4");
        compact.mv("e7", "e5");
        compact.mv("g1", "f3");
        compact.start_variation();
        compact.mv("b8", "c6");
        compact.mv("f1", "b5");
        compact.end_line();
        compact.mv("d7", "d6");
        compact.mv("d2", "d4");
        let stream = compact.finish();

        let start_pos = Chess::default();
        let mut game = Game::default();
        crate::cbh::moves::decode_moves(&mut game, 0, &stream, false).unwrap();

        // Extract mainline from the decoded game AST
        let mut expected = Vec::new();
        let mut curr = 0;
        while let Some(&child) = game.nodes[curr].children.first() {
            let parent_pos = &game.nodes[curr].pos;
            let ply = game.nodes[child].mv.as_ref().unwrap();
            let ucimove = crate::chess::UciMove::from_ascii(ply.uci.as_bytes()).unwrap();
            let mv = ucimove.to_move(parent_pos).unwrap();
            expected.push((parent_pos.position_hash(), encode_move(mv).unwrap()));
            curr = child;
        }

        // Stream via zero-allocation fast streamer
        let mut streamed = Vec::new();
        stream_cbh_mainline(&start_pos, 0, &stream, false, u32::MAX, &mut |key, code| {
            streamed.push((key, code));
        })
        .unwrap();

        assert_eq!(streamed, expected);
        assert_eq!(streamed.len(), 5, "5 mainline moves (e4 e5 Nf3 Nc6 Bb5)");
    }

    #[test]
    fn stream_cbh_mainline_honours_max_plies() {
        let mut compact = Compact::new(&tables::MODE_0, true);
        compact.mv("e2", "e4");
        compact.mv("e7", "e5");
        compact.mv("g1", "f3");
        compact.mv("b8", "c6");
        let stream = compact.finish();

        let start_pos = Chess::default();
        let mut streamed = Vec::new();
        stream_cbh_mainline(&start_pos, 0, &stream, false, 2, &mut |key, code| {
            streamed.push((key, code));
        })
        .unwrap();

        assert_eq!(streamed.len(), 2, "must halt exactly at max_plies");
    }

    #[test]
    fn stream_cbh_mainline_handles_promotion() {
        use crate::chess::Fen;
        // Start position with pawn ready to promote on a7
        let fen: Fen = "8/P7/8/8/8/8/8/4K2k w - - 0 1".parse().unwrap();
        let start_pos: Chess = fen
            .into_position(crate::chess::CastlingMode::Standard)
            .unwrap();

        let mut compact = Compact::new(&tables::MODE_0, true);
        // a7-a8=Q
        compact.two_byte(move_word("a7", "a8", 1));
        let stream = compact.finish();

        let mut game = Game::default();
        game.nodes[0].pos = start_pos.clone();
        crate::cbh::moves::decode_moves(&mut game, 0, &stream, false).unwrap();

        let mut expected = Vec::new();
        let mut curr = 0;
        while let Some(&child) = game.nodes[curr].children.first() {
            let parent_pos = &game.nodes[curr].pos;
            let ply = game.nodes[child].mv.as_ref().unwrap();
            let ucimove = crate::chess::UciMove::from_ascii(ply.uci.as_bytes()).unwrap();
            let mv = ucimove.to_move(parent_pos).unwrap();
            expected.push((parent_pos.position_hash(), encode_move(mv).unwrap()));
            curr = child;
        }

        let mut streamed = Vec::new();
        stream_cbh_mainline(&start_pos, 0, &stream, false, u32::MAX, &mut |key, code| {
            streamed.push((key, code));
        })
        .unwrap();

        assert_eq!(streamed, expected);
        assert_eq!(streamed.len(), 1);
    }

    #[test]
    fn stream_cbh_mainline_handles_compact_one_byte_moves() {
        let start_pos = Chess::default();
        // Encode 1. e4 e5 using compact 1-byte CBH pawn double-push code (128).
        let mut compact = Compact::new(&tables::MODE_0, true);
        compact.code(128);
        compact.ply += 1;
        compact.code(128);
        compact.ply += 1;
        let stream = compact.finish();

        let mut game = Game::default();
        crate::cbh::moves::decode_moves(&mut game, 0, &stream, false).unwrap();
        assert_eq!(game.mainline_len(), 2);

        let mut expected = Vec::new();
        let mut curr = 0;
        while let Some(&child) = game.nodes[curr].children.first() {
            let parent_pos = &game.nodes[curr].pos;
            let ply = game.nodes[child].mv.as_ref().unwrap();
            let ucimove = crate::chess::UciMove::from_ascii(ply.uci.as_bytes()).unwrap();
            let mv = ucimove.to_move(parent_pos).unwrap();
            expected.push((parent_pos.position_hash(), encode_move(mv).unwrap()));
            curr = child;
        }
        let mut streamed = Vec::new();
        stream_cbh_mainline(&start_pos, 0, &stream, false, u32::MAX, &mut |key, code| {
            streamed.push((key, code));
        })
        .unwrap();
        assert_eq!(streamed.len(), 2);
        assert_eq!(streamed, expected);
    }
}

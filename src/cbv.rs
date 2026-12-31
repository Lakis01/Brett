//! ChessBase `.cbv` database archives.
//!
//! A `.cbv` is a container around a classic `.cbh` database.  Brett does not
//! read games out of the file directly: it materialises the handful of
//! database members that the classic reader needs into a private cache and then
//! opens the extracted `.cbh` through [`crate::cbh::CbhLibrary`].  Assets such
//! as board bitmaps and HTML reports are deliberately not extracted.
//!
//! The container codec for reading is the clean-room, MIT-licensed
//! `cbvault-format` crate.  Keeping the extraction here means a first open is
//! the only expensive step; later opens reuse the cache and are as fast as a
//! normal classic database.
//!
//! Packing is Brett's own writer, implemented from the container's published
//! byte layout (8-byte header, 173-byte member records, block-framed member
//! streams) as documented by the MIT `cbvault-format` specification and
//! observed in independently produced archives; no ChessBase code is used.
//! Members are written with stored (mode 0) blocks only, so a packed archive
//! is larger than a ChessBase-compressed one but every block is a plain
//! verbatim run.  [`write_database`] writes a classic CBH set with the
//! existing [`crate::cbh`] writer and packs its core members, so any source
//! Brett can load games from can be packed, subject to the classic CBH
//! format's documented limits.

use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use cbvault_format::archive::Archive;

/// Database members the classic reader can consume.  `.cbj` is only needed
/// when one of the large streams crosses the 4 GiB boundary.
const DATABASE_EXTENSIONS: &[&str] = &["cbh", "cbg", "cba", "cbp", "cbt", "cbc", "cbs"];

/// Materialise the database members of `archive` and return the path of the
/// extracted `.cbh`.
///
/// The cache lives under `<config>/brett/cbv` (or the platform cache
/// fallback).  It is keyed by the archive's canonical path, size and mtime, so
/// replacing the archive never silently reuses stale data.
pub fn materialize(archive: &Path) -> Result<PathBuf> {
    materialize_with_progress(archive, |_| {})
}

/// Same as [`materialize`], with a callback for the member currently being
/// decoded.  The callback runs on the caller's thread and is intended for a
/// status line or progress channel.
pub fn materialize_with_progress(
    archive: &Path,
    mut progress: impl FnMut(&str),
) -> Result<PathBuf> {
    let metadata = fs::metadata(archive)
        .with_context(|| format!("reading ChessBase archive metadata {}", archive.display()))?;
    let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
    let since_epoch = modified.duration_since(UNIX_EPOCH).unwrap_or_default();
    let cache_dir = cache_root().join(cache_key(archive, metadata.len(), since_epoch.as_secs()));
    let complete = cache_dir.join(".complete");
    let cached_cbh = cache_dir.join("database.cbh");

    if complete.is_file() && cached_cbh.is_file() {
        return Ok(cached_cbh);
    }
    if cache_dir.exists() {
        // A previous extraction was interrupted.  Never mix its files with a
        // fresh attempt.
        let _ = fs::remove_dir_all(&cache_dir);
    }

    let archive_data = Archive::open(archive)
        .with_context(|| format!("opening ChessBase archive {}", archive.display()))?;
    let root: Vec<_> = archive_data
        .list()
        .iter()
        .filter(|member| !member.is_asset())
        .collect();
    let wide_needed = root.iter().any(|member| {
        let ext = extension(member.name());
        (ext == "cbg" || ext == "cba") && member.size() >= (1u64 << 32)
    });
    let needed: Vec<_> = root
        .into_iter()
        .filter(|member| {
            let ext = extension(member.name());
            DATABASE_EXTENSIONS.contains(&ext.as_str()) || (wide_needed && ext == "cbj")
        })
        .collect();
    if !needed
        .iter()
        .any(|member| extension(member.name()) == "cbh")
    {
        bail!(
            "{} does not contain a classic ChessBase .cbh database",
            archive.display()
        );
    }

    let parent = cache_dir
        .parent()
        .context("the ChessBase cache directory has no parent")?;
    fs::create_dir_all(parent)
        .with_context(|| format!("creating ChessBase cache {}", parent.display()))?;
    let staging = cache_dir.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)
        .with_context(|| format!("creating ChessBase staging directory {}", staging.display()))?;

    let extract_result = (|| -> Result<()> {
        for member in &needed {
            progress(member.name());
            let bytes = archive_data
                .decode(member)
                .with_context(|| format!("decoding archive member {}", member.name()))?;
            // The classic reader discovers companions from the `.cbh` stem.
            // Rename every extracted member to that same stem so the archive's
            // original base name (which can contain spaces) is irrelevant.
            let name = format!("database.{}", extension(member.name()));
            let destination = staging.join(&name);
            let file = File::create(&destination)
                .with_context(|| format!("creating {}", destination.display()))?;
            let mut writer = BufWriter::new(file);
            writer
                .write_all(&bytes)
                .with_context(|| format!("writing {}", destination.display()))?;
            writer
                .flush()
                .with_context(|| format!("flushing {}", destination.display()))?;
        }
        let marker = staging.join(".complete");
        fs::write(&marker, archive.display().to_string())
            .with_context(|| format!("writing cache marker {}", marker.display()))?;
        Ok(())
    })();

    if let Err(err) = extract_result {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    fs::rename(&staging, &cache_dir).with_context(|| {
        format!(
            "installing ChessBase cache {} -> {}",
            staging.display(),
            cache_dir.display()
        )
    })?;
    Ok(cached_cbh)
}

/// Container header size: magic prefix, u16 member count, magic suffix.
const HEADER_LEN: u64 = 8;
/// One member-table record.
const ENTRY_LEN: u64 = 173;
/// The name/excerpt field at the start of a member record.
const NAME_FIELD_LEN: usize = 128;
/// Offset of the redundant 32-bit (offset, packed, size) trio in a record.
const TRIO_OFFSET: usize = 128;
/// Offset of the 64-bit (offset, 0, packed, size) quartet in a record.
const QUARTET_OFFSET: usize = 149;
/// Block head: u16 payload length plus an unnamed u16 word that readers skip.
const BLOCK_HEAD_LEN: usize = 4;
/// Mode byte for a verbatim (stored) block.
const MODE_STORED: u8 = 0x00;
/// Largest stored body one block can carry: the payload length (mode byte
/// plus body) is a u16.
const STORED_BODY_MAX: usize = u16::MAX as usize - 1;
/// Member counts are a u16 in the header.
const MAX_MEMBERS: usize = u16::MAX as usize;
/// Offsets and sizes are duplicated as u32 in the record trio, so packed
/// archives stay below the 4 GiB boundary in v1.
const MAX_U32: u64 = u32::MAX as u64;

/// Result of a completed `.cbv` pack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CbvWriteReport {
    /// Games written by [`write_database`]; 0 for a raw [`pack_archive`].
    pub games: usize,
    /// Members stored in the archive.
    pub members: usize,
    /// Size of the finished `.cbv` file.
    pub bytes: u64,
    /// Sum of the decoded member sizes.
    pub decoded_bytes: u64,
}

/// Pack a classic ChessBase database at `path` (which must end in `.cbv`).
///
/// The games are written with the classic CBH writer into a temporary
/// directory and the resulting core companion set (`cbh`, `cbg`, `cba`,
/// `cbp`, `cbt`, `cbc`, `cbs`, plus `cbj` when the wide companion is
/// emitted) is packed as the archive's members.  Loss characteristics are
/// those of the classic CBH format; see `docs/CBH.md`.
pub fn write_database<I>(path: &Path, games: I) -> Result<CbvWriteReport>
where
    I: IntoIterator<Item = Result<crate::domain::Game>>,
{
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cbv"))
    {
        bail!(
            "CBV export target must end in .cbv (got {})",
            path.display()
        );
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        bail!("export folder {} does not exist", parent.display());
    }
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Brett export")
        .to_string();

    // Member names are "<stem>.<ext>" and must fit the 128-byte name field
    // (with its NUL); fail before writing the whole CBH set.
    if stem.len() + 4 >= NAME_FIELD_LEN {
        bail!(
            "CBV archive name stem {:?} is too long for the 128-byte member name field",
            stem
        );
    }

    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    let staging = match parent {
        Some(parent) => parent.join(format!(".{stem}.brett-cbv-{}", unique_suffix())),
        None => PathBuf::from(format!(".{stem}.brett-cbv-{}", unique_suffix())),
    };
    fs::create_dir(&staging)
        .with_context(|| format!("creating CBV staging directory {}", staging.display()))?;
    let guard = StagingGuard {
        path: staging.clone(),
    };

    let cbh_path = staging.join(format!("{stem}.cbh"));
    let cbh_report = crate::cbh::write_database_with_options(
        &cbh_path,
        crate::cbh::CbhWriteOptions::default(),
        games,
    )
    .context("writing the classic CBH set inside the CBV archive")?;

    let mut members: Vec<(String, PathBuf)> = crate::cbh::core_companion_files(&cbh_path)
        .into_iter()
        .filter(|member| member.exists())
        .filter_map(|member| {
            member
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| (name.to_string(), member.clone()))
        })
        .collect();
    let wide = cbh_path.with_extension("cbj");
    if wide.exists()
        && let Some(name) = wide.file_name().and_then(|name| name.to_str())
    {
        members.push((name.to_string(), wide));
    }

    let mut report = pack_archive(path, &members)?;
    report.games = cbh_report.games;

    drop(guard);
    Ok(report)
}

/// Pack `members` (archive name, source file) into a `.cbv` container at
/// `path`, using stored blocks only.
///
/// Members are stored in byte order of their names.  The finished archive
/// is written to a temporary file beside `path` and renamed over it
/// atomically, so a failed pack never leaves a partial archive at `path`.
pub fn pack_archive(path: &Path, members: &[(String, PathBuf)]) -> Result<CbvWriteReport> {
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cbv"))
    {
        bail!(
            "CBV export target must end in .cbv (got {})",
            path.display()
        );
    }
    if members.is_empty() {
        bail!("cannot pack a CBV archive with no members");
    }
    if members.len() > MAX_MEMBERS {
        bail!("CBV archives hold at most {MAX_MEMBERS} members");
    }

    let mut plans: Vec<MemberPlan> = Vec::with_capacity(members.len());
    for (name, source) in members {
        validate_member_name(name)?;
        let size = fs::metadata(source)
            .with_context(|| format!("reading CBV member {}", source.display()))?
            .len();
        if size > MAX_U32 {
            bail!("CBV member {name:?} is {size} bytes, exceeding the 4 GiB member limit");
        }
        plans.push(MemberPlan {
            name: name.clone(),
            source: source.clone(),
            size,
            offset: 0,
            packed: 0,
        });
    }
    plans.sort_by(|left, right| left.name.as_bytes().cmp(right.name.as_bytes()));
    if plans.windows(2).any(|pair| pair[0].name == pair[1].name) {
        bail!("duplicate CBV member name");
    }

    let mut offset = HEADER_LEN + ENTRY_LEN * plans.len() as u64;
    let mut decoded_bytes = 0u64;
    for plan in &mut plans {
        plan.offset = offset;
        plan.packed = stored_packed_size(plan.size);
        offset = offset
            .checked_add(plan.packed)
            .context("CBV archive size overflow")?;
        if plan.offset > MAX_U32 || plan.packed > MAX_U32 || offset > MAX_U32 {
            bail!("CBV archive would exceed the 4 GiB container limit");
        }
        decoded_bytes += plan.size;
    }

    let unique = unique_suffix();
    let tmp_path = temp_path(path, &unique);
    let guard = TempGuard {
        paths: vec![tmp_path.clone()],
    };
    write_container(&tmp_path, &plans)?;
    install_file(&tmp_path, path).context("installing the packed CBV archive")?;
    drop(guard);

    let bytes = fs::metadata(path)
        .with_context(|| format!("reading packed CBV archive {}", path.display()))?
        .len();
    Ok(CbvWriteReport {
        games: 0,
        members: plans.len(),
        bytes,
        decoded_bytes,
    })
}

struct MemberPlan {
    name: String,
    source: PathBuf,
    size: u64,
    offset: u64,
    packed: u64,
}

/// Packed stream length for `size` decoded bytes of stored blocks.  An empty
/// member still carries one block holding only its mode byte, because a
/// zero-length stream is not a valid member.
fn stored_packed_size(size: u64) -> u64 {
    if size == 0 {
        return (BLOCK_HEAD_LEN + 1) as u64;
    }
    let blocks = size.div_ceil(STORED_BODY_MAX as u64);
    size + blocks * (BLOCK_HEAD_LEN + 1) as u64
}

fn validate_member_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() >= NAME_FIELD_LEN {
        bail!("CBV member name {name:?} does not fit the 128-byte name field");
    }
    if name
        .bytes()
        .any(|byte| byte == 0 || byte == b'/' || byte == b'\\')
    {
        bail!("CBV member name {name:?} must be a plain file name");
    }
    if Path::new(name).file_name().and_then(|n| n.to_str()) != Some(name) {
        bail!("CBV member name {name:?} must be a plain file name");
    }
    Ok(())
}

fn write_container(path: &Path, plans: &[MemberPlan]) -> Result<()> {
    let file =
        File::create(path).with_context(|| format!("creating CBV archive {}", path.display()))?;
    let mut writer = BufWriter::new(file);

    // Header: prefix, member count, suffix.
    writer.write_all(&[0x08, 0x00])?;
    writer.write_all(&(plans.len() as u16).to_le_bytes())?;
    writer.write_all(&[0xAD, 0x00, 0x03, 0x00])?;

    // Member table, in name byte order (plans are sorted by the caller).
    for plan in plans {
        let mut record = [0u8; ENTRY_LEN as usize];
        // Name field: the name, a NUL, then zeros.  Real archives carry a
        // per-member residue after the NUL that readers ignore; zero is the
        // deterministic equivalent.
        record[..plan.name.len()].copy_from_slice(plan.name.as_bytes());
        // 32-bit trio and 64-bit quartet carry the same three numbers; the
        // quartet's reserved word between offset and packed is zero.
        let trio = TRIO_OFFSET;
        record[trio..trio + 4].copy_from_slice(&(plan.offset as u32).to_le_bytes());
        record[trio + 4..trio + 8].copy_from_slice(&(plan.packed as u32).to_le_bytes());
        record[trio + 8..trio + 12].copy_from_slice(&(plan.size as u32).to_le_bytes());
        // The nine segment bytes between trio and quartet are left zero;
        // readers keep them for reporting and do not interpret them.
        // The quartet repeats offset (u32, then a zero reserved word), packed
        // (u64), and size (u64) at +0, +8, and +16.
        let quartet = QUARTET_OFFSET;
        record[quartet..quartet + 4].copy_from_slice(&(plan.offset as u32).to_le_bytes());
        record[quartet + 8..quartet + 16].copy_from_slice(&plan.packed.to_le_bytes());
        record[quartet + 16..quartet + 24].copy_from_slice(&plan.size.to_le_bytes());
        writer.write_all(&record)?;
    }

    // Data pool, in table order.
    let mut buffer = vec![0u8; STORED_BODY_MAX];
    for plan in plans {
        let mut source = File::open(&plan.source)
            .with_context(|| format!("opening CBV member {}", plan.source.display()))?;
        let mut decoded = 0u64;
        let mut written = 0u64;
        loop {
            // Fill each block completely (retrying on interruption) so the
            // emitted block count matches the precomputed packed size even
            // if the OS returns short reads.
            let mut filled = 0usize;
            while filled < buffer.len() {
                match source.read(&mut buffer[filled..]) {
                    Ok(0) => break,
                    Ok(read) => filled += read,
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(err) => {
                        return Err(err).with_context(|| {
                            format!("reading CBV member {}", plan.source.display())
                        });
                    }
                }
            }
            if filled == 0 {
                break;
            }
            // Payload length counts the mode byte.
            writer.write_all(&((filled + 1) as u16).to_le_bytes())?;
            writer.write_all(&0u16.to_le_bytes())?;
            writer.write_all(&[MODE_STORED])?;
            writer.write_all(&buffer[..filled])?;
            decoded += filled as u64;
            written += (filled + BLOCK_HEAD_LEN + 1) as u64;
        }
        if decoded == 0 {
            writer.write_all(&1u16.to_le_bytes())?;
            writer.write_all(&0u16.to_le_bytes())?;
            writer.write_all(&[MODE_STORED])?;
            written += (BLOCK_HEAD_LEN + 1) as u64;
        }
        if decoded != plan.size || written != plan.packed {
            bail!(
                "CBV member {:?} changed size while packing ({} bytes read, {} written, {} bytes and {} packed expected)",
                plan.name,
                decoded,
                written,
                plan.size,
                plan.packed
            );
        }
    }

    writer.flush().context("flushing the CBV archive")?;
    let file = writer
        .into_inner()
        .map_err(|err| err.into_error())
        .context("flushing the CBV archive")?;
    file.sync_all().context("syncing the CBV archive")?;
    Ok(())
}

/// Move `temporary` onto `target` with a single rename, which atomically
/// replaces an existing file on both Unix and Windows.
fn install_file(temporary: &Path, target: &Path) -> Result<()> {
    fs::rename(temporary, target)
        .with_context(|| format!("moving {} to {}", temporary.display(), target.display()))?;
    // Best-effort durability of the rename itself on Unix.
    #[cfg(unix)]
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
        && let Ok(dir) = File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn temp_path(target: &Path, unique: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "brett-export".to_string());
    target.with_file_name(format!(".{name}.{unique}.tmp"))
}

fn unique_suffix() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    )
}

struct TempGuard {
    paths: Vec<PathBuf>,
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        for path in &self.paths {
            let _ = fs::remove_file(path);
        }
    }
}

struct StagingGuard {
    path: PathBuf,
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The extracted cache directory, for diagnostics and cleanup commands.
pub fn cache_root() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("brett-test-cbv-{}", std::process::id()))
    }
    #[cfg(not(test))]
    {
        crate::settings::cache_dir()
            .map(|dir| dir.join("cbv"))
            .unwrap_or_else(|| std::env::temp_dir().join("brett-cbv"))
    }
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn cache_key(path: &Path, len: u64, modified_secs: u64) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in path.as_os_str().to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for value in [len, modified_secs] {
        for byte in value.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_changes_with_metadata() {
        let path = Path::new("/tmp/example.cbv");
        assert_ne!(
            cache_key(path, 1, 2),
            cache_key(path, 1, 3),
            "mtime must invalidate the cache"
        );
        assert_ne!(
            cache_key(path, 1, 2),
            cache_key(path, 2, 2),
            "size must invalidate the cache"
        );
    }

    #[test]
    fn extension_is_case_insensitive() {
        assert_eq!(extension("Mega Database 2025.CBH"), "cbh");
        assert_eq!(extension("no-extension"), "");
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "brett-cbv-writer-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn pack_archive_round_trips_through_the_reader() {
        let dir = TempDir::new();
        let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let text = b"hello cbv".to_vec();
        let big_path = dir.0.join("big.bin");
        let text_path = dir.0.join("small.txt");
        let empty_path = dir.0.join("empty.dat");
        fs::write(&big_path, &big).unwrap();
        fs::write(&text_path, &text).unwrap();
        fs::write(&empty_path, b"").unwrap();

        let target = dir.0.join("out.cbv");
        // Deliberately unsorted: the writer must store members in name order.
        let report = pack_archive(
            &target,
            &[
                ("small.txt".to_string(), text_path),
                ("big.bin".to_string(), big_path.clone()),
                ("empty.dat".to_string(), empty_path),
            ],
        )
        .unwrap();
        assert_eq!(report.members, 3);
        assert_eq!(report.decoded_bytes, (big.len() + text.len()) as u64);

        let archive = Archive::open(&target).unwrap();
        let names: Vec<&str> = archive.list().iter().map(|m| m.name()).collect();
        assert_eq!(names, ["big.bin", "empty.dat", "small.txt"]);
        for member in archive.list() {
            let expected = match member.name() {
                "big.bin" => &big,
                "small.txt" => &text,
                "empty.dat" => &Vec::new(),
                other => panic!("unexpected member {other}"),
            };
            assert_eq!(
                &archive.decode(member).unwrap(),
                expected,
                "{}",
                member.name()
            );
        }
        // Streams tile the pool contiguously from the end of the table.
        let mut next_end = None;
        for member in archive.list() {
            if let Some(end) = next_end {
                assert_eq!(member.offset(), end);
            }
            next_end = Some(member.end());
        }
        assert_eq!(next_end.unwrap(), report.bytes);
    }

    #[test]
    fn pack_archive_rejects_bad_targets_and_names() {
        let dir = TempDir::new();
        let source = dir.0.join("a.txt");
        fs::write(&source, b"x").unwrap();
        assert!(pack_archive(&dir.0.join("out.zip"), &[("a.txt".into(), source.clone())]).is_err());
        assert!(
            pack_archive(
                &dir.0.join("out.cbv"),
                &[("a/b.txt".into(), source.clone())]
            )
            .is_err()
        );
        assert!(pack_archive(&dir.0.join("out.cbv"), &[("x".repeat(128), source)]).is_err());
    }

    #[test]
    fn pack_archive_replaces_existing_and_preserves_it_on_failure() {
        let dir = TempDir::new();
        let source = dir.0.join("a.txt");
        fs::write(&source, b"new content").unwrap();
        let target = dir.0.join("out.cbv");
        fs::write(&target, b"previous archive bytes").unwrap();

        pack_archive(&target, &[("a.txt".to_string(), source.clone())]).unwrap();
        let archive = Archive::open(&target).unwrap();
        assert_eq!(archive.list().len(), 1);
        assert_eq!(
            archive.decode(&archive.list()[0]).unwrap(),
            b"new content".to_vec()
        );

        // A failed pack (missing member source) leaves the existing
        // archive untouched.
        let before = fs::read(&target).unwrap();
        let missing = dir.0.join("does-not-exist.txt");
        assert!(pack_archive(&target, &[("a.txt".to_string(), missing)]).is_err());
        assert_eq!(fs::read(&target).unwrap(), before);
    }

    #[test]
    fn write_database_rejects_overlong_stem_up_front() {
        let dir = TempDir::new();
        let path = dir.0.join(format!("{}.cbv", "x".repeat(130)));
        let error =
            write_database(&path, std::iter::empty::<Result<crate::domain::Game>>()).unwrap_err();
        assert!(error.to_string().contains("too long"), "{error:#}");
        // No staging directory was left behind.
        let leftovers: Vec<_> = fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains("brett-cbv-"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn write_database_round_trips_through_cbv_reader() {
        let dir = TempDir::new();
        let path = dir.0.join("games.cbv");
        let games = crate::domain::parse_pgn(
            br#"[Event "Pack Test"]
[Site "Test Site"]
[Date "2026.10.27"]
[Round "1"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]
[WhiteElo "2500"]
[BlackElo "2400"]

1. e4 e5 {King pawn.} 2. Nf3 (2. Bc4 Nf6) 2... d6 $1 3. d4 1-0

[Event "Second"]
[Site "Elsewhere"]
[Date "2026.10.28"]
[Round "2"]
[White "Carol"]
[Black "Dan"]
[Result "0-1"]

1. d4 d5 2. c4 e6 0-1
"#,
        )
        .unwrap();

        let report = write_database(&path, games.iter().cloned().map(Ok)).unwrap();
        assert_eq!(report.games, 2);
        assert_eq!(report.members, 7);
        assert!(report.bytes > report.decoded_bytes);

        // The independent reader sees the seven core members.
        let archive = Archive::open(&path).unwrap();
        let mut extensions: Vec<String> =
            archive.list().iter().map(|m| extension(m.name())).collect();
        extensions.sort();
        assert_eq!(
            extensions,
            ["cba", "cbc", "cbg", "cbh", "cbp", "cbs", "cbt"]
        );

        // And Brett's own CBV open path recovers both games.
        let library = crate::cbh::CbhLibrary::open_cbv(&path).unwrap();
        assert_eq!(library.len(), 2);
        let loaded = library.load(0).unwrap();
        assert_eq!(loaded.header("White"), Some("Alice"));
        assert_eq!(loaded.header("Black"), Some("Bob"));
    }
}

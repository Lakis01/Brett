//! Typst renderer and on-disk bundle writer.
//!
//! The renderer turns the backend-neutral document into a small, readable
//! Typst source file. Diagram assets are written next to the source in a
//! dedicated folder, so the generated file is self-contained apart from the
//! local Typst compiler.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use super::{Diagram, PrintDocument, PrintItem, ReviewPrintReport};

/// Files written by [`write_bundle`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrintBundle {
    pub source: PathBuf,
    pub diagrams: Vec<PathBuf>,
}

/// Render a document as Typst source that references `diagrams/…` assets.
pub fn source(document: &PrintDocument) -> String {
    source_with_diagram_dir(document, "diagrams")
}

/// Write the Typst source and its SVG diagrams next to `path`.
///
/// The diagram folder is named `<stem>_diagrams`. Only old `diagram-*.svg`
/// files in that folder are removed, so unrelated files are left untouched.
pub fn write_bundle(path: &Path, document: &PrintDocument) -> Result<PrintBundle> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("print");
    let folder_name = format!("{stem}_diagrams");
    let folder = parent.join(&folder_name);

    fs::create_dir_all(&folder)
        .with_context(|| format!("creating diagram folder {}", folder.display()))?;
    for entry in fs::read_dir(&folder).with_context(|| format!("reading {}", folder.display()))? {
        let entry = entry.with_context(|| format!("reading {}", folder.display()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("diagram-") && name.ends_with(".svg") {
            fs::remove_file(entry.path())
                .with_context(|| format!("removing stale diagram {}", entry.path().display()))?;
        }
    }

    let mut diagrams = Vec::with_capacity(document.diagrams.len());
    for (index, diagram) in document.diagrams.iter().enumerate() {
        let file_name = format!("diagram-{:02}.svg", index + 1);
        let diagram_path = folder.join(&file_name);
        fs::write(&diagram_path, &diagram.svg)
            .with_context(|| format!("writing diagram {}", diagram_path.display()))?;
        diagrams.push(diagram_path);
    }

    let folder_name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "diagrams".to_string());
    let source = source_with_diagram_dir(document, &folder_name);
    fs::write(path, source).with_context(|| format!("writing {}", path.display()))?;

    Ok(PrintBundle {
        source: path.to_path_buf(),
        diagrams,
    })
}

/// Write a Typst Game Review report, its SVG evaluation graph, and key SVG
/// board diagrams next to `path`.
pub fn write_review_bundle(path: &Path, report: &ReviewPrintReport) -> Result<PrintBundle> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("review");
    let folder_name = format!("{stem}_diagrams");
    let folder = parent.join(&folder_name);

    fs::create_dir_all(&folder)
        .with_context(|| format!("creating diagram folder {}", folder.display()))?;
    for entry in fs::read_dir(&folder).with_context(|| format!("reading {}", folder.display()))? {
        let entry = entry.with_context(|| format!("reading {}", folder.display()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if (name.starts_with("diagram-") || name == "eval-graph.svg") && name.ends_with(".svg") {
            fs::remove_file(entry.path())
                .with_context(|| format!("removing stale diagram {}", entry.path().display()))?;
        }
    }

    let mut diagrams = Vec::with_capacity(report.game_doc.diagrams.len() + 1);
    let eval_path = folder.join("eval-graph.svg");
    fs::write(&eval_path, &report.eval_svg)
        .with_context(|| format!("writing eval graph {}", eval_path.display()))?;
    diagrams.push(eval_path);

    for (index, diagram) in report.game_doc.diagrams.iter().enumerate() {
        let file_name = format!("diagram-{:02}.svg", index + 1);
        let diagram_path = folder.join(&file_name);
        fs::write(&diagram_path, &diagram.svg)
            .with_context(|| format!("writing diagram {}", diagram_path.display()))?;
        diagrams.push(diagram_path);
    }

    let folder_name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "diagrams".to_string());
    let src = review_source(report, &folder_name);
    fs::write(path, src).with_context(|| format!("writing {}", path.display()))?;

    Ok(PrintBundle {
        source: path.to_path_buf(),
        diagrams,
    })
}

/// Render a Game Review report as Typst source referencing `<diagram_dir>/...`.
pub fn review_source(report: &ReviewPrintReport, diagram_dir: &str) -> String {
    let mut out = String::with_capacity(12 * 1024);
    out.push_str("// Generated by Brett Game Review. Do not edit by hand.\n");
    out.push_str("#set page(\n");
    out.push_str("  paper: \"a4\",\n");
    out.push_str("  margin: (x: 1.45cm, top: 1.9cm, bottom: 1.45cm),\n");
    out.push_str("  header: context {\n");
    out.push_str("    set text(size: 7.5pt, fill: luma(85))\n");
    out.push_str("    grid(\n");
    out.push_str("      columns: (1fr, auto),\n");
    out.push_str(&format!(
        "      [#text({})],\n",
        typst_string(&format!(
            "Brett Game Review · {}",
            header_line(&report.game_doc)
        ))
    ));
    out.push_str("      counter(page).display(),\n");
    out.push_str("    )\n");
    out.push_str("    v(-0.2em)\n");
    out.push_str("    line(length: 100%, stroke: 0.4pt + luma(170))\n");
    out.push_str("  },\n");
    out.push_str(")\n");
    out.push_str("#set text(font: (\"DejaVu Serif\", \"Liberation Serif\", \"Georgia\", \"Times New Roman\", \"Cambria\"), size: 9.2pt)\n");
    out.push_str("#set par(justify: true, leading: 0.52em, spacing: 0.35em)\n\n");

    // Heading card
    write_heading(&report.game_doc, &mut out);

    // Summary accuracy + quality grid
    let w_acc = report.white_accuracy.as_deref().unwrap_or("—");
    let b_acc = report.black_accuracy.as_deref().unwrap_or("—");
    let w_acpl = report.white_acpl.as_deref().unwrap_or("—");
    let b_acpl = report.black_acpl.as_deref().unwrap_or("—");

    out.push_str("#grid(\n");
    out.push_str("  columns: (1fr, 1.2fr),\n");
    out.push_str("  column-gutter: 1.2em,\n");
    out.push_str("  [\n");
    out.push_str("    #text(size: 9.5pt, weight: \"bold\")[Accuracy & Phases]\n");
    out.push_str("    #v(0.2em)\n");
    out.push_str("    #table(\n");
    out.push_str("      columns: (1fr, auto, auto),\n");
    out.push_str("      stroke: 0.4pt + luma(195),\n");
    out.push_str("      inset: 4pt,\n");
    out.push_str("      align: (left, right, right),\n");
    out.push_str(&format!(
        "      [*Metric*], [#text(weight: \"bold\", {})], [#text(weight: \"bold\", {})],\n",
        typst_string(&report.white_name),
        typst_string(&report.black_name)
    ));
    out.push_str(&format!(
        "      [Accuracy], [#text(weight: \"bold\", {})], [#text(weight: \"bold\", {})],\n",
        typst_string(w_acc),
        typst_string(b_acc)
    ));
    out.push_str(&format!(
        "      [Avg CP Loss], [#text({})], [#text({})],\n",
        typst_string(w_acpl),
        typst_string(b_acpl)
    ));
    for (phase, wv, bv) in &report.phase_lines {
        out.push_str(&format!(
            "      [#text({})], [#text({})], [#text({})],\n",
            typst_string(phase),
            typst_string(wv),
            typst_string(bv)
        ));
    }
    out.push_str("    )\n");
    if report.book_plies > 0 {
        out.push_str(&format!(
            "    #text(size: 7.8pt, fill: luma(90), {})\n",
            typst_string(&format!(
                "Opening book skipped: {} plies",
                report.book_plies
            ))
        ));
    }
    out.push_str("  ],\n");
    out.push_str("  [\n");
    out.push_str("    #text(size: 9.5pt, weight: \"bold\")[Move Quality Breakdown]\n");
    out.push_str("    #v(0.2em)\n");
    if report.quality_rows.is_empty() {
        out.push_str("    #text(size: 8.5pt, fill: luma(95))[No graded moves.]\n");
    } else {
        out.push_str("    #table(\n");
        out.push_str("      columns: (auto, 1fr, auto, auto),\n");
        out.push_str("      stroke: 0.4pt + luma(195),\n");
        out.push_str("      inset: 3.5pt,\n");
        out.push_str("      align: (center, left, right, right),\n");
        out.push_str("      [], [*Category*], [*White*], [*Black*],\n");
        for (sym, label, wc, bc) in &report.quality_rows {
            out.push_str(&format!(
                "      [#text(weight: \"bold\", {})], [#text({})], [{}], [{}],\n",
                typst_string(sym),
                typst_string(label),
                wc,
                bc
            ));
        }
        out.push_str("    )\n");
    }
    out.push_str("  ],\n");
    out.push_str(")\n#v(0.4em)\n\n");

    // Evaluation graph
    let eval_path = format!("{diagram_dir}/eval-graph.svg");
    out.push_str("#text(size: 9.5pt, weight: \"bold\")[Evaluation Graph]\n#v(0.15em)\n");
    out.push_str(&format!(
        "#image({}, width: 100%)\n#v(0.4em)\n\n",
        typst_string(&eval_path)
    ));

    // Key insights
    if !report.takeaways.is_empty() {
        out.push_str("#block(fill: luma(246), stroke: 0.4pt + luma(200), radius: 3pt, inset: 6pt, width: 100%)[\n");
        out.push_str("  #text(size: 9pt, weight: \"bold\")[Insights]\n  #v(0.15em)\n");
        for (k, v) in &report.takeaways {
            out.push_str(&format!(
                "  #text(size: 8.4pt, weight: \"bold\", {}) #text(size: 8.4pt, {}) #linebreak()\n",
                typst_string(&format!("{k}:")),
                typst_string(v)
            ));
        }
        out.push_str("]\n#v(0.4em)\n\n");
    }

    // Key moments summary table
    if !report.key_moments.is_empty() {
        out.push_str("#text(size: 9.5pt, weight: \"bold\")[Key Moments]\n#v(0.15em)\n");
        out.push_str("#table(\n");
        out.push_str("  columns: (auto, auto, auto, 1fr, auto),\n");
        out.push_str("  stroke: 0.4pt + luma(200),\n");
        out.push_str("  inset: 4pt,\n");
        out.push_str("  align: (left, center, right, left, left),\n");
        out.push_str("  [*Move*], [*Grade*], [*Eval*], [*Note*], [*Better*],\n");
        for m in &report.key_moments {
            let loss = m.cp_loss.map(|l| format!(" (-{l})")).unwrap_or_default();
            out.push_str(&format!(
                "  [#text(weight: \"bold\", {})], [#text({})], [#text({})], [#text({})], [#text(size: 8pt, {})],\n",
                typst_string(&m.move_label),
                typst_string(&format!("{} {}", m.symbol, m.quality_label)),
                typst_string(&m.eval_text),
                typst_string(&format!("{}{}", m.explanation, loss)),
                typst_string(if m.best_line.is_empty() { "—" } else { &m.best_line })
            ));
        }
        out.push_str(")\n#v(0.5em)\n\n");
    }

    // Annotated game moves + key board diagrams in 2 columns
    out.push_str("#text(size: 9.5pt, weight: \"bold\")[Annotated Game Score]\n#v(0.2em)\n");
    out.push_str("#columns(2, gutter: 1.1em)[\n");
    let mut used = std::collections::BTreeSet::new();
    write_items(
        &report.game_doc.game.items,
        0,
        diagram_dir,
        &report.game_doc.diagrams,
        &mut used,
        &mut out,
    );
    let result = report.game_doc.game.result.trim();
    if !result.is_empty() && result != "*" {
        out.push_str(&format!(
            "\n#block(above: 0.4em, below: 0.4em)[#text(weight: \"bold\", {})]\n",
            typst_string(result)
        ));
    }
    for (index, diagram) in report.game_doc.diagrams.iter().enumerate() {
        if used.insert(index) {
            write_diagram(diagram, index, 0, diagram_dir, &mut out);
        }
    }
    out.push_str("]\n");
    out
}

/// Compile a generated `.typ` file to PDF with `BRETT_TYPST` or `typst`.
pub fn compile_pdf(typst_path: &Path, pdf_path: &Path) -> Result<()> {
    let compiler = std::env::var_os("BRETT_TYPST")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("typst"));
    let mut cmd = Command::new(&compiler);
    cmd.arg("compile").arg(typst_path).arg(pdf_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = cmd
        .output()
        .with_context(|| {
            format!(
                "could not run {}; install Typst or set BRETT_TYPST",
                compiler.display()
            )
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        if stderr.is_empty() {
            bail!("Typst compilation failed with status {}", output.status);
        }
        bail!("Typst compilation failed: {stderr}");
    }
    Ok(())
}

fn source_with_diagram_dir(document: &PrintDocument, diagram_dir: &str) -> String {
    let mut out = String::with_capacity(8 * 1024);
    out.push_str("// Generated by Brett. Do not edit by hand.\n");
    out.push_str("#set page(\n");
    out.push_str("  paper: \"a4\",\n");
    out.push_str("  margin: (x: 1.55cm, top: 2.1cm, bottom: 1.5cm),\n");
    out.push_str("  columns: 2,\n");
    out.push_str("  header: context {\n");
    out.push_str("    set text(size: 7.5pt, fill: luma(80))\n");
    out.push_str("    grid(\n");
    out.push_str("      columns: (1fr, auto),\n");
    out.push_str(&format!(
        "      [#text({})],\n",
        typst_string(&header_line(document))
    ));
    out.push_str("      counter(page).display(),\n");
    out.push_str("    )\n");
    out.push_str("    v(-0.2em)\n");
    out.push_str("    line(length: 100%, stroke: 0.4pt + luma(160))\n");
    out.push_str("  },\n");
    out.push_str(")\n");
    out.push_str("#set text(font: (\"DejaVu Serif\", \"Liberation Serif\", \"Georgia\", \"Times New Roman\", \"Cambria\"), size: 9.5pt)\n");
    out.push_str("#set par(justify: true, leading: 0.55em, spacing: 0.35em)\n\n");

    write_heading(document, &mut out);

    let mut used = std::collections::BTreeSet::new();
    write_items(
        &document.game.items,
        0,
        diagram_dir,
        &document.diagrams,
        &mut used,
        &mut out,
    );

    let result = document.game.result.trim();
    if !result.is_empty() && result != "*" {
        out.push_str(&format!(
            "\n#block(above: 0.4em, below: 0.4em)[#text(weight: \"bold\", {})]\n",
            typst_string(result)
        ));
    }

    // Trailing diagrams (start diagram for empty games, or final-position diagram)
    // are placed after the result.
    for (index, diagram) in document.diagrams.iter().enumerate() {
        if used.insert(index) {
            write_diagram(diagram, index, 0, diagram_dir, &mut out);
        }
    }
    out
}

fn write_heading(document: &PrintDocument, out: &mut String) {
    let white = header(document, "White").unwrap_or("?");
    let black = header(document, "Black").unwrap_or("?");
    let white_elo = header(document, "WhiteElo").filter(|elo| !elo.trim().is_empty());
    let black_elo = header(document, "BlackElo").filter(|elo| !elo.trim().is_empty());
    let eco = header(document, "ECO")
        .filter(|code| !code.trim().is_empty())
        .unwrap_or_default();
    let event_line = ["Event", "Site", "Round"]
        .iter()
        .filter_map(|key| header(document, key))
        .filter(|value| !value.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let date = header(document, "Date")
        .filter(|date| !date.trim().is_empty())
        .unwrap_or("");

    out.push_str("#block(breakable: false, width: 100%)[\n");
    out.push_str("  #set par(justify: false)\n");
    out.push_str("  #grid(\n");
    out.push_str("    columns: (1fr, auto),\n");
    out.push_str("    column-gutter: 1em,\n");
    out.push_str("    align: (left, right),\n");
    out.push_str("    [\n");
    out.push_str("      #grid(\n");
    out.push_str("        columns: (1fr, auto),\n");
    out.push_str("        column-gutter: 0.6em,\n");
    out.push_str("        row-gutter: 0.12em,\n");
    out.push_str("        align: (left, right),\n");
    write_player_row(out, "white", white, white_elo);
    write_player_row(out, "black", black, black_elo);
    out.push_str("      )\n");
    out.push_str("    ],\n");
    out.push_str(&format!(
        "    [#text(size: 10pt, weight: \"bold\", fill: luma(60), {})],\n",
        typst_string(eco)
    ));
    out.push_str("  )\n");

    if !event_line.is_empty() || !date.is_empty() {
        out.push_str("  #grid(\n");
        out.push_str("    columns: (1fr, auto),\n");
        out.push_str("    column-gutter: 1em,\n");
        out.push_str("    align: (left, right),\n");
        out.push_str(&format!(
            "    [#text(size: 8.5pt, fill: luma(70), {})],\n",
            typst_string(&event_line)
        ));
        out.push_str(&format!(
            "    [#text(size: 8.5pt, fill: luma(70), {})],\n",
            typst_string(date)
        ));
        out.push_str("  )\n");
    }

    let mut lines = Vec::new();
    if let Some(fen) = &document.game.start_fen {
        lines.push(format!("Start position: {fen}"));
    }
    if let Some(variant) = &document.game.variant {
        lines.push(format!("Variant: {variant}"));
    }
    for line in &lines {
        out.push_str(&format!(
            "  #text(size: 8.5pt, fill: luma(70), {})\n",
            typst_string(line)
        ));
    }
    out.push_str("]\n#v(0.4em)\n\n");
}

fn write_player_row(out: &mut String, color: &str, name: &str, elo: Option<&str>) {
    let (fill, stroke) = if color == "white" {
        ("white", ", stroke: 0.6pt + luma(60)")
    } else {
        ("black", "")
    };
    out.push_str(&format!(
        "        [#box(width: 0.7em, height: 0.7em, fill: {fill}{stroke}) #text(size: 11pt, weight: \"bold\", {})], [#text(size: 8.5pt, fill: luma(70), {})],\n",
        typst_string(name),
        typst_string(elo.unwrap_or(""))
    ));
}

fn write_items(
    items: &[PrintItem],
    depth: usize,
    diagram_dir: &str,
    diagrams: &[Diagram],
    used: &mut std::collections::BTreeSet<usize>,
    out: &mut String,
) {
    for item in items {
        match item {
            PrintItem::Move(mv) => {
                if mv.bold {
                    out.push_str(&format!(
                        "#text(weight: \"bold\", {}) ",
                        typst_string(&mv.text)
                    ));
                } else {
                    out.push_str(&format!("#text({}) ", typst_string(&mv.text)));
                }
            }
            PrintItem::Comment(text) => {
                out.push_str(&format!(
                    "#block(inset: (left: {:.1}em), above: 0.15em, below: 0.15em)[#text({})]\n",
                    indent(depth),
                    typst_string(text)
                ));
            }
            PrintItem::Annotation(text) => {
                out.push_str(&format!(
                    "#block(inset: (left: {:.1}em), above: 0.05em, below: 0.15em)[#text(size: 8pt, fill: luma(90), {})]\n",
                    indent(depth),
                    typst_string(text)
                ));
            }
            PrintItem::Variation(items) => {
                out.push_str(&format!(
                    "#block(inset: (left: {:.1}em), above: 0.15em, below: 0.15em)[#text(\"[\") ",
                    indent(depth)
                ));
                write_items(items, depth + 1, diagram_dir, diagrams, used, out);
                out.push_str("#text(\"]\")]\n");
            }
            PrintItem::Diagram(index) => {
                if let Some(diagram) = diagrams.get(*index) {
                    used.insert(*index);
                    write_diagram(diagram, *index, depth, diagram_dir, out);
                }
            }
        }
    }
}

fn write_diagram(
    diagram: &Diagram,
    index: usize,
    depth: usize,
    diagram_dir: &str,
    out: &mut String,
) {
    ensure_paragraph_break(out);
    let path = format!("{diagram_dir}/diagram-{:02}.svg", index + 1);
    out.push_str(&format!(
        "#block(breakable: false, inset: (left: {:.1}em), above: 0.4em, below: 0.4em)[#image({}, width: 86%) #linebreak() #text(size: 8pt, style: \"italic\", {})]\n",
        indent(depth),
        typst_string(&path),
        typst_string(&diagram.caption)
    ));
    out.push('\n');
}

/// Start the diagram on a fresh paragraph so the moves before it are laid out
/// as a complete unit and the moves after it continue after the board.
fn ensure_paragraph_break(out: &mut String) {
    if out.is_empty() {
        return;
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn indent(depth: usize) -> f64 {
    (depth + 1) as f64 * 1.2
}

fn header_line(document: &PrintDocument) -> String {
    format!(
        "Brett print · {} · {} · {}",
        document.meta.source, document.meta.owner, document.meta.date
    )
}

fn header<'a>(document: &'a PrintDocument, key: &str) -> Option<&'a str> {
    document
        .game
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

/// Write a Prep Dossier Typst bundle (`.typ` + `<stem>_diagrams/diagram-*.svg`).
pub fn write_prep_dossier_bundle(path: &Path, doc: &super::PrepDossierDoc) -> Result<PrintBundle> {
    let (folder, folder_name) = prepare_studio_diagram_dir(path, "dossier")?;
    let mut diagrams = Vec::with_capacity(doc.diagrams.len());
    for (i, d) in doc.diagrams.iter().enumerate() {
        let p = folder.join(format!("diagram-{:02}.svg", i + 1));
        fs::write(&p, &d.svg).with_context(|| format!("writing {}", p.display()))?;
        diagrams.push(p);
    }
    let mut out = String::new();
    out.push_str("// Generated by Brett Print Studio — Prep Dossier.\n");
    out.push_str("#set page(paper: \"a4\", margin: (x: 1.4cm, top: 1.8cm, bottom: 1.4cm))\n");
    out.push_str("#set text(font: (\"DejaVu Sans\", \"Liberation Sans\", \"Helvetica Neue\", \"Segoe UI\", \"Arial\"), size: 9pt)\n\n");
    out.push_str(&format!("#text(size: 16pt, weight: \"bold\", {}) #linebreak()\n", typst_string(&doc.title)));
    if !doc.subtitle.is_empty() {
        out.push_str(&format!("#text(size: 9.5pt, fill: luma(85), {}) #linebreak()\n", typst_string(&doc.subtitle)));
    }
    out.push_str(&format!(
        "#text(size: 7.5pt, fill: luma(110), {})\n#v(0.5em)\n#line(length: 100%, stroke: 0.5pt + luma(180))\n#v(0.5em)\n",
        typst_string(&format!("{} · {} · {}", doc.meta.source, doc.meta.owner, doc.meta.date))
    ));
    if !doc.bullets.is_empty() {
        out.push_str("#block(fill: luma(246), stroke: 0.4pt + luma(200), radius: 3pt, inset: 7pt, width: 100%)[\n");
        for (k, v) in &doc.bullets {
            out.push_str(&format!(
                "  #text(weight: \"bold\", {}) #text({}) #linebreak()\n",
                typst_string(&format!("{k}:")),
                typst_string(v)
            ));
        }
        out.push_str("]\n#v(0.5em)\n");
    }
    if !doc.table_headers.is_empty() && !doc.table_rows.is_empty() {
        let cols = vec!["auto"; doc.table_headers.len()].join(", ");
        out.push_str(&format!("#table(\n  columns: ({cols}),\n  stroke: 0.4pt + luma(195),\n  inset: 4pt,\n"));
        let hdr = doc
            .table_headers
            .iter()
            .map(|h| format!("[#text(weight: \"bold\", {})]", typst_string(h)))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("  {hdr},\n"));
        for row in &doc.table_rows {
            let cells = row
                .iter()
                .map(|c| format!("[#text({})]", typst_string(c)))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!("  {cells},\n"));
        }
        out.push_str(")\n#v(0.6em)\n");
    }
    if !doc.diagrams.is_empty() {
        out.push_str("#grid(\n  columns: (1fr, 1fr),\n  gutter: 1em,\n");
        for (i, d) in doc.diagrams.iter().enumerate() {
            let svg_path = format!("{folder_name}/diagram-{:02}.svg", i + 1);
            out.push_str(&format!(
                "  block(breakable: false)[#text(weight: \"bold\", size: 8.5pt, {}) #linebreak() #image({}, width: 92%) #if {} != \"\" [#text(size: 7.5pt, fill: luma(80), {})]],\n",
                typst_string(&d.title),
                typst_string(&svg_path),
                typst_string(&d.subtitle),
                typst_string(&d.subtitle),
            ));
        }
        out.push_str(")\n");
    }
    fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(PrintBundle {
        source: path.to_path_buf(),
        diagrams,
    })
}

/// Write a 2-page Tactical Worksheet bundle (puzzles on page 1, answer key on page 2).
pub fn write_tactical_worksheet_bundle(
    path: &Path,
    doc: &super::TacticalWorksheetDoc,
) -> Result<PrintBundle> {
    let (folder, folder_name) = prepare_studio_diagram_dir(path, "worksheet")?;
    let mut diagrams = Vec::with_capacity(doc.items.len());
    for (i, d) in doc.items.iter().enumerate() {
        let p = folder.join(format!("diagram-{:02}.svg", i + 1));
        fs::write(&p, &d.svg).with_context(|| format!("writing {}", p.display()))?;
        diagrams.push(p);
    }
    let mut out = String::new();
    out.push_str("// Generated by Brett Print Studio — Tactical Worksheet.\n");
    out.push_str("#set page(paper: \"a4\", margin: (x: 1.4cm, top: 1.7cm, bottom: 1.4cm))\n");
    out.push_str("#set text(font: (\"DejaVu Sans\", \"Liberation Sans\", \"Helvetica Neue\", \"Segoe UI\", \"Arial\"), size: 9pt)\n\n");
    out.push_str(&format!("#text(size: 16pt, weight: \"bold\", {}) #linebreak()\n", typst_string(&doc.title)));
    out.push_str(&format!("#text(size: 9pt, fill: luma(90), {}) #v(0.6em)\n", typst_string(&doc.subtitle)));
    out.push_str("#grid(\n  columns: (1fr, 1fr),\n  gutter: 1em,\n");
    for (i, d) in doc.items.iter().enumerate() {
        let svg_path = format!("{folder_name}/diagram-{:02}.svg", i + 1);
        out.push_str(&format!(
            "  block(breakable: false)[#text(weight: \"bold\", {}) #linebreak() #text(size: 7.5pt, fill: luma(85), {}) #image({}, width: 92%)],\n",
            typst_string(&format!("#{} · {}", i + 1, d.subtitle)),
            typst_string(&d.title),
            typst_string(&svg_path),
        ));
    }
    out.push_str(")\n#pagebreak()\n");
    out.push_str("#text(size: 14pt, weight: \"bold\")[Answer Key]\n#v(0.5em)\n");
    out.push_str("#table(\n  columns: (auto, 1fr, auto),\n  stroke: 0.4pt + luma(195),\n  inset: 5pt,\n  [#text(weight: \"bold\", \"#\")], [*Position*], [*Solution*],\n");
    for (i, d) in doc.items.iter().enumerate() {
        out.push_str(&format!(
            "  [{}], [#text({})], [#text(weight: \"bold\", {})],\n",
            i + 1,
            typst_string(&d.title),
            typst_string(&d.solution),
        ));
    }
    out.push_str(")\n");
    fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(PrintBundle {
        source: path.to_path_buf(),
        diagrams,
    })
}

/// Write a Structure Handout bundle with SVG diagrams and strategic plans.
pub fn write_structure_handout_bundle(
    path: &Path,
    doc: &super::StructureHandoutDoc,
) -> Result<PrintBundle> {
    let (folder, folder_name) = prepare_studio_diagram_dir(path, "handout")?;
    let mut diagrams = Vec::with_capacity(doc.plans.len());
    for (i, d) in doc.plans.iter().enumerate() {
        let p = folder.join(format!("diagram-{:02}.svg", i + 1));
        fs::write(&p, &d.svg).with_context(|| format!("writing {}", p.display()))?;
        diagrams.push(p);
    }
    let mut out = String::new();
    out.push_str("// Generated by Brett Print Studio — Structure Handout.\n");
    out.push_str("#set page(paper: \"a4\", margin: (x: 1.4cm, top: 1.8cm, bottom: 1.4cm))\n");
    out.push_str("#set text(font: (\"DejaVu Serif\", \"Liberation Serif\", \"Georgia\", \"Times New Roman\", \"Cambria\"), size: 9.2pt)\n\n");
    out.push_str(&format!(
        "#text(size: 16pt, weight: \"bold\", {}) #linebreak()\n#text(size: 8pt, fill: luma(100), {}) #v(0.6em)\n",
        typst_string(&format!("{} — Strategic Plans", doc.family_name)),
        typst_string(&format!("Brett Structure Handout · {}", doc.meta.date)),
    ));
    for (i, p) in doc.plans.iter().enumerate() {
        let svg_path = format!("{folder_name}/diagram-{:02}.svg", i + 1);
        out.push_str(&format!(
            "#block(breakable: false, stroke: 0.4pt + luma(200), radius: 3pt, inset: 7pt, width: 100%)[\n  #grid(\n    columns: (5.5cm, 1fr),\n    column-gutter: 1em,\n    [#image({}, width: 100%)],\n    [#text(size: 10.5pt, weight: \"bold\", {}) #linebreak() #text(size: 8.5pt, style: \"italic\", fill: luma(70), {}) #v(0.3em) #text({})],\n  )\n]\n#v(0.5em)\n",
            typst_string(&svg_path),
            typst_string(&p.title),
            typst_string(&p.subtitle),
            typst_string(&p.solution),
        ));
    }
    fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(PrintBundle {
        source: path.to_path_buf(),
        diagrams,
    })
}

/// Render an SVG chart comparing the ideal remaining-clock curve against peer mean and actual pacing,
/// with visually shaded Avg Prep, Middlegame, and Avg Endgame phase zones.
fn render_clock_curve_svg(report: &crate::clock_analysis::ClockAnalysisReport) -> String {
    let w = 540.0f32;
    let h = 210.0f32;
    let max_move = report
        .curve
        .iter()
        .map(|p| p.move_number)
        .max()
        .unwrap_or(40)
        .max(40);
    let pad_l = 40.0f32;
    let pad_r = 18.0f32;
    let pad_t = 32.0f32;
    let pad_b = 30.0f32;
    let inner_w = w - pad_l - pad_r;
    let inner_h = h - pad_t - pad_b;
    let x_for =
        |mv: u32| pad_l + ((mv as f32).clamp(0.0, max_move as f32) / max_move as f32) * inner_w;
    let y_for = |pct: f64| pad_t + (1.0 - (pct as f32).clamp(0.0, 100.0) / 100.0) * inner_h;

    let prep_end = report
        .prep_exit_move
        .map(|(m, _)| m)
        .unwrap_or(10)
        .clamp(4, max_move.saturating_sub(6));
    let eg_start = report
        .endgame_start_move
        .unwrap_or(35)
        .max(prep_end.saturating_add(4))
        .min(max_move.saturating_sub(2));
    let has_prep_data = report.prep_exit_move.is_some();

    let mut svg = String::with_capacity(4096);
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\">"
    ));
    svg.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"#fafbfc\" stroke=\"#d0d7de\" rx=\"4\"/>"
    ));

    // Shaded phase zones: Avg Prep, Middlegame, Avg Endgame
    let x0 = x_for(0);
    let x_prep = x_for(prep_end);
    let x_eg = x_for(eg_start);
    let x_end = x_for(max_move);
    svg.push_str(&format!(
        "<rect x=\"{x0:.1}\" y=\"{pad_t:.1}\" width=\"{:.1}\" height=\"{inner_h:.1}\" fill=\"#dbeafe\" fill-opacity=\"0.42\"/>",
        (x_prep - x0).max(0.0)
    ));
    svg.push_str(&format!(
        "<rect x=\"{x_prep:.1}\" y=\"{pad_t:.1}\" width=\"{:.1}\" height=\"{inner_h:.1}\" fill=\"#ccfbf1\" fill-opacity=\"0.24\"/>",
        (x_eg - x_prep).max(0.0)
    ));
    svg.push_str(&format!(
        "<rect x=\"{x_eg:.1}\" y=\"{pad_t:.1}\" width=\"{:.1}\" height=\"{inner_h:.1}\" fill=\"#ffedd5\" fill-opacity=\"0.48\"/>",
        (x_end - x_eg).max(0.0)
    ));
    // Dashed phase boundary dividers
    svg.push_str(&format!(
        "<line x1=\"{x_prep:.1}\" y1=\"{pad_t:.1}\" x2=\"{x_prep:.1}\" y2=\"{:.1}\" stroke=\"#2563eb\" stroke-width=\"1\" stroke-dasharray=\"3,3\" stroke-opacity=\"0.65\"/>",
        pad_t + inner_h
    ));
    svg.push_str(&format!(
        "<line x1=\"{x_eg:.1}\" y1=\"{pad_t:.1}\" x2=\"{x_eg:.1}\" y2=\"{:.1}\" stroke=\"#c2410c\" stroke-width=\"1\" stroke-dasharray=\"3,3\" stroke-opacity=\"0.65\"/>",
        pad_t + inner_h
    ));
    // Phase header labels inside the top of each zone (short fallback when narrow)
    let prep_w = x_prep - x0;
    let prep_lbl = if prep_w >= 80.0 {
        if has_prep_data {
            format!("Avg Prep (0–{prep_end})")
        } else {
            format!("Opening (0–{prep_end})")
        }
    } else {
        "Prep".to_string()
    };
    let mg_w = x_eg - x_prep;
    let mg_lbl = if mg_w >= 72.0 { "Middlegame" } else { "MG" };
    let eg_w = x_end - x_eg;
    let eg_lbl = if eg_w >= 84.0 {
        format!("Avg Endgame ({eg_start}+)")
    } else {
        "Endgame".to_string()
    };
    svg.push_str(&format!(
        "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"8\" font-weight=\"bold\" fill=\"#1d4ed8\" text-anchor=\"middle\">{prep_lbl}</text>",
        (x0 + x_prep) * 0.5,
        pad_t + 10.0
    ));
    svg.push_str(&format!(
        "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"8\" font-weight=\"bold\" fill=\"#0f766e\" text-anchor=\"middle\">{mg_lbl}</text>",
        (x_prep + x_eg) * 0.5,
        pad_t + 10.0
    ));
    svg.push_str(&format!(
        "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"8\" font-weight=\"bold\" fill=\"#9a3412\" text-anchor=\"middle\">{eg_lbl}</text>",
        (x_eg + x_end) * 0.5,
        pad_t + 10.0
    ));
    if max_move > 40 {
        let x40 = x_for(40);
        svg.push_str(&format!(
            "<line x1=\"{x40:.1}\" y1=\"{pad_t:.1}\" x2=\"{x40:.1}\" y2=\"{:.1}\" stroke=\"#9a6700\" stroke-width=\"0.9\" stroke-dasharray=\"2,3\" stroke-opacity=\"0.65\"/>",
            pad_t + inner_h
        ));
        svg.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"7.5\" fill=\"#9a6700\" text-anchor=\"end\">TC 40</text>",
            x40 - 3.0,
            pad_t + inner_h - 4.0
        ));
    }

    for pct in [0.0, 25.0, 50.0, 75.0, 100.0] {
        let y = y_for(pct);
        svg.push_str(&format!(
            "<line x1=\"{pad_l}\" y1=\"{y:.1}\" x2=\"{:.1}\" y2=\"{y:.1}\" stroke=\"#e1e4e8\" stroke-width=\"0.8\"/>",
            w - pad_r
        ));
        svg.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"9\" fill=\"#57606a\" text-anchor=\"end\">{:.0}%</text>",
            pad_l - 6.0,
            y + 3.0,
            pct
        ));
    }
    let mut mv = 0u32;
    while mv <= max_move {
        let x = x_for(mv);
        svg.push_str(&format!(
            "<text x=\"{x:.1}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"9\" fill=\"#57606a\" text-anchor=\"middle\">{mv}</text>",
            h - 10.0
        ));
        mv += 5;
    }
    svg.push_str(&format!(
        "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"sans-serif\" font-size=\"8\" fill=\"#6e7781\" text-anchor=\"end\">Move</text>",
        w - pad_r,
        h - 1.5
    ));
    // Ideal curve (dashed green, moves 0..=40)
    let mut ideal_pts = String::new();
    for mv in 0u32..=40 {
        let pct = crate::clock_analysis::ideal_remaining_fraction(mv, 40) * 100.0;
        if !ideal_pts.is_empty() {
            ideal_pts.push(' ');
        }
        ideal_pts.push_str(&format!("{:.1},{:.1}", x_for(mv), y_for(pct)));
    }
    svg.push_str(&format!(
        "<polyline points=\"{ideal_pts}\" fill=\"none\" stroke=\"#2da44e\" stroke-width=\"1.8\" stroke-dasharray=\"5,3\"/>"
    ));
    // Dotted reserve guide past Move 40
    if max_move > 40 {
        let p40 = crate::clock_analysis::ideal_remaining_fraction(40, 40) * 100.0;
        svg.push_str(&format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"#2da44e\" stroke-width=\"1.2\" stroke-dasharray=\"2,3\" stroke-opacity=\"0.65\"/>",
            x_for(40),
            y_for(p40),
            x_for(max_move),
            y_for(p40)
        ));
    }
    // Peer mean curve (dashed teal)
    let has_peer_curve = report
        .peer_comparison
        .as_ref()
        .is_some_and(|pc| pc.peer_curve.len() >= 2);
    if let Some(pc) = &report.peer_comparison
        && pc.peer_curve.len() >= 2
    {
        let mut peer_pts = String::new();
        for &(pmv, ppct) in &pc.peer_curve {
            if !peer_pts.is_empty() {
                peer_pts.push(' ');
            }
            peer_pts.push_str(&format!("{:.1},{:.1}", x_for(pmv), y_for(ppct)));
        }
        svg.push_str(&format!(
            "<polyline points=\"{peer_pts}\" fill=\"none\" stroke=\"#0f766e\" stroke-width=\"1.8\" stroke-dasharray=\"4,2\"/>"
        ));
    }
    // Actual curve (solid blue)
    let mut act_pts = String::new();
    for p in &report.curve {
        if let Some(pct) = p.actual_pct {
            if !act_pts.is_empty() {
                act_pts.push(' ');
            }
            act_pts.push_str(&format!("{:.1},{:.1}", x_for(p.move_number), y_for(pct)));
        }
    }
    if !act_pts.is_empty() {
        svg.push_str(&format!(
            "<polyline points=\"{act_pts}\" fill=\"none\" stroke=\"#0969da\" stroke-width=\"2.4\"/>"
        ));
    }
    for p in &report.curve {
        if let Some(pct) = p.actual_pct {
            svg.push_str(&format!(
                "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"3\" fill=\"#0969da\"/>",
                x_for(p.move_number),
                y_for(pct)
            ));
        }
    }
    // Dedicated top legend bar above plot area (never overlaps phase labels)
    let mut lx = w - pad_r;
    svg.push_str(&format!(
        "<text x=\"{lx:.1}\" y=\"16\" font-family=\"sans-serif\" font-size=\"8.8\" fill=\"#0969da\" text-anchor=\"end\">— Actual</text>"
    ));
    lx -= 54.0;
    if has_peer_curve {
        svg.push_str(&format!(
            "<text x=\"{lx:.1}\" y=\"16\" font-family=\"sans-serif\" font-size=\"8.8\" fill=\"#0f766e\" text-anchor=\"end\">-- Peer Mean</text>"
        ));
        lx -= 72.0;
    }
    svg.push_str(&format!(
        "<text x=\"{lx:.1}\" y=\"16\" font-family=\"sans-serif\" font-size=\"8.8\" fill=\"#2da44e\" text-anchor=\"end\">-- Optimal S-Curve</text>"
    ));
    svg.push_str("</svg>");
    svg
}

/// Write a printable Typst Clock Usage Analysis report with its SVG curve chart
/// and key-moment board diagrams (with move arrows and clock-drop pills) next to `path`.
pub fn write_clock_report_bundle(
    path: &Path,
    report: &crate::clock_analysis::ClockAnalysisReport,
) -> Result<PrintBundle> {
    let (folder, folder_name) = prepare_studio_diagram_dir(path, "clock_report")?;
    let mut diagrams = Vec::new();

    let curve_path = folder.join("clock-curve.svg");
    fs::write(&curve_path, render_clock_curve_svg(report))
        .with_context(|| format!("writing clock curve {}", curve_path.display()))?;
    diagrams.push(curve_path);

    let mut moment_svgs: Vec<Option<String>> = Vec::new();
    for (idx, m) in report.key_moments.iter().take(6).enumerate() {
        if let Ok(fen) = m.fen.parse::<crate::chess::Fen>()
            && let Ok(pos) = fen.into_position(crate::chess::CastlingMode::Standard)
        {
            let file_name = format!("diagram-{:02}.svg", idx + 1);
            let p = folder.join(&file_name);
            let orient = m.mover_color.unwrap_or(crate::chess::Color::White);
            let arrow = m
                .move_uci
                .as_deref()
                .and_then(|u| u.parse::<crate::chess::UciMove>().ok())
                .and_then(|mv| Some((mv.from()?, mv.to()?)));
            let svg = super::render_board_svg_with_arrow(&pos, orient, arrow);
            if fs::write(&p, svg).is_ok() {
                diagrams.push(p);
                moment_svgs.push(Some(format!("{folder_name}/{file_name}")));
                continue;
            }
        }
        moment_svgs.push(None);
    }

    let mut out = String::with_capacity(8 * 1024);
    out.push_str("// Generated by Brett Clock Usage Analysis. Do not edit by hand.\n");
    out.push_str("#set page(paper: \"a4\", margin: (x: 1.5cm, top: 1.7cm, bottom: 1.5cm))\n");
    out.push_str("#set text(font: (\"DejaVu Serif\", \"Liberation Serif\", \"Georgia\", \"Times New Roman\", \"Cambria\"), size: 9.2pt)\n\n");
    // Main-board-inspired dark rounded clock pill & clock-drop visualizer.
    out.push_str(
        "#let clock_pill(label, frac, bg, brd, fg, bar) = {\n\
           box(fill: rgb(bg), stroke: 1pt + rgb(brd), radius: 3.5pt, inset: (x: 7pt, y: 4pt), [\n\
             #text(font: (\"DejaVu Sans Mono\", \"Liberation Mono\", \"Courier New\"), size: 10.5pt, weight: \"bold\", fill: rgb(fg), label)\n\
             #v(-2.5pt)\n\
             #box(width: 44pt, height: 2.2pt, fill: rgb(\"#323846\"), radius: 1pt, [\n\
               #place(left, box(width: 44pt * calc.clamp(frac, 0.02, 1.0), height: 2.2pt, fill: rgb(bar), radius: 1pt))\n\
             ])\n\
           ])\n\
         }\n",
    );
    out.push_str(
        "#let clock_drop(before, after, spent, inc_note, bf, af, b_bg, b_brd, b_fg, b_bar, a_bg, a_brd, a_fg, a_bar) = {\n\
           grid(columns: (auto, auto, auto), align: horizon, column-gutter: 6pt,\n\
             clock_pill(before, bf, b_bg, b_brd, b_fg, b_bar),\n\
             align(center, [\n\
               #text(size: 7.8pt, weight: \"bold\", fill: rgb(\"#9a6700\"))[−#spent]\n\
               #if inc_note != \"\" [ #text(size: 6.8pt, fill: luma(110))[#inc_note] ]\n\
               #v(-4pt)\n\
               #text(size: 9pt, fill: rgb(\"#57606a\"))[───▶]\n\
             ]),\n\
             clock_pill(after, af, a_bg, a_brd, a_fg, a_bar),\n\
           )\n\
         }\n\n",
    );

    out.push_str(&format!(
        "= {}\n",
        typst_string(&format!("Clock Usage Analysis — {}", report.subject_name))
    ));
    out.push_str(&format!(
        "#text(size: 8.5pt, fill: luma(90))[{} · {} · {} clocked games (N_eff = {:.1}, {} scanned)]\n\n",
        typst_string(report.level.label()),
        typst_string(report.decay_mode.short_label()),
        report.games_analyzed,
        report.effective_games,
        report.games_scanned
    ));
    let ewma = report
        .ewma_score
        .map(|s| format!("{s:.0} / 100"))
        .unwrap_or_else(|| "—".to_string());
    let corr = report
        .time_complexity_r
        .map(|r| format!("{r:+.2}"))
        .unwrap_or_else(|| "—".to_string());
    let exit_s = report
        .prep_exit_move
        .map(|(m, dt)| {
            format!(
                "Move {m} ({})",
                crate::clock_analysis::format_spent_duration(dt)
            )
        })
        .unwrap_or_else(|| "—".to_string());
    out.push_str(&format!(
        "#table(columns: (1fr, 1fr, 1fr, 1fr), inset: 6pt, stroke: 0.4pt + luma(195),\n\
         [*Archetype*\\ #text({})], [*EWMA Score*\\ #text({})], [*Time Trouble*\\ {:.0}%], [*Complexity r*\\ #text({})])\n\n",
        typst_string(report.archetype.label()),
        typst_string(&ewma),
        report.time_trouble_rate_pct,
        typst_string(&corr),
    ));
    let eg_start_s = report
        .endgame_start_move
        .map(|m| format!("Move {m}+"))
        .unwrap_or_else(|| "—".to_string());
    out.push_str(&format!(
        "#text(size: 8.5pt, fill: luma(80))[Median prep exit: #text({}) · Avg endgame start: #text({}) · #text({})]\n\n",
        typst_string(&exit_s),
        typst_string(&eg_start_s),
        typst_string(report.archetype.description())
    ));
    out.push_str("== Remaining Clock Curve (Move 1 discounted; Ideal vs Peers vs Actual)\n");
    out.push_str(&format!(
        "#image(\"{folder_name}/clock-curve.svg\", width: 100%)\n\n"
    ));

    if let Some(pc) = &report.peer_comparison
        && !pc.metrics.is_empty()
    {
        out.push_str(&format!(
            "== Peer Comparison (vs. {})\n",
            typst_string(&pc.rating_band_label)
        ));
        out.push_str(&format!(
            "#text(size: 8pt, fill: luma(95))[{}]\n\n",
            typst_string(&pc.source.label(pc.live_peer_games))
        ));
        out.push_str("#table(columns: (2fr, 1fr, 1fr, 1.3fr), inset: 4.5pt, stroke: 0.4pt + luma(195),\n");
        out.push_str("[*Behavior*], [*You*], [*Peer Mean*], [*Tendency*],\n");
        for m in &pc.metrics {
            let fmt_v = |v: f64| match m.unit.as_str() {
                "%" => format!("{v:.1}%"),
                "moves" => format!("Mv {v:.1}"),
                "r" | "" => format!("{v:+.2}"),
                u => format!("{v:.1} {u}"),
            };
            out.push_str(&format!(
                "[#text({})], [{}], [{}], [#text({})],\n",
                typst_string(&m.label),
                fmt_v(m.player_value),
                fmt_v(m.peer_mean),
                typst_string(&m.summary_tag),
            ));
        }
        out.push_str(")\n");
        if !pc.takeaway.is_empty() {
            out.push_str(&format!(
                "#text(size: 8.5pt, fill: luma(65))[*Insight:* #text({})]\n\n",
                typst_string(&pc.takeaway)
            ));
        }
    }

    if let Some(eg) = &report.endgame_stats
        && eg.games_reaching_endgame > 0
    {
        let eg_avg = eg
            .avg_move_time_secs
            .map(crate::clock_analysis::format_spent_duration)
            .unwrap_or_else(|| "—".to_string());
        let mg_avg = eg
            .middlegame_avg_move_time_secs
            .map(crate::clock_analysis::format_spent_duration)
            .unwrap_or_else(|| "—".to_string());
        let eg_acc = eg
            .avg_endgame_accuracy
            .map(|a| format!("{a:.0}% ({} blunders)", eg.endgame_blunders))
            .unwrap_or_else(|| "—".to_string());
        out.push_str("== Endgame Clock Usage (Move 41+)\n");
        out.push_str(&format!(
            "#table(columns: (1.2fr, 1fr, 1fr, 1fr), inset: 5pt, stroke: 0.4pt + luma(195),\n\
             [*Games 41+*\\ {} ({} SD, {} +bonus)], [*Avg think (41+)*\\ #text({}) (MG: #text({}))], [*Endgame TT*\\ {:.0}%], [*Endgame Acc*\\ #text({})])\n\n",
            eg.games_reaching_endgame,
            eg.sudden_death_games,
            eg.stage_bonus_games,
            typst_string(&eg_avg),
            typst_string(&mg_avg),
            eg.endgame_time_trouble_rate_pct,
            typst_string(&eg_acc),
        ));
    }

    if !report.state_buckets.is_empty() {
        out.push_str("== Accuracy & Errors by Clock State\n");
        out.push_str("#table(columns: (2fr, auto, auto, auto, auto, auto, auto), inset: 4.5pt, stroke: 0.4pt + luma(195),\n");
        out.push_str("[*Clock State*], [*Moves*], [*?!*], [*?*], [*??*], [*Acc*], [*Avg C*],\n");
        for b in &report.state_buckets {
            let acc = b.avg_accuracy.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into());
            let cx = b.avg_complexity.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into());
            out.push_str(&format!(
                "[#text({})], [{}], [{}], [{}], [{}], [{}], [{}],\n",
                typst_string(&b.label),
                b.moves,
                b.inaccuracies,
                b.mistakes,
                b.blunders,
                acc,
                cx
            ));
        }
        out.push_str(")\n\n");
    }

    if !report.key_moments.is_empty() {
        let sev_colors = |secs: f64, frac: f64| -> (&str, &str, &str, &str) {
            if frac <= 0.15 || secs <= 10.0 {
                ("#361B20", "#E05A5A", "#F27A7A", "#E05A5A")
            } else if frac <= 0.35 || secs <= 30.0 {
                ("#2E271C", "#D9A245", "#F0C66F", "#E5B55A")
            } else {
                ("#1B212A", "#4A5568", "#ECEFF4", "#569C68")
            }
        };
        out.push_str("== Notable Clock Moments\n");
        for (idx, m) in report.key_moments.iter().take(6).enumerate() {
            let extra_cx = m.complexity.map(|v| format!(" · C={v:.0}")).unwrap_or_default();
            let extra_wd = m.win_drop_pct.map(|v| format!(" · -{v:.0}% win")).unwrap_or_default();
            let heading = format!("{} · {}", m.game_label, m.move_label);
            let spent_s = crate::clock_analysis::format_spent_duration(m.move_time_secs);
            let after_s = crate::clock_analysis::format_clock_readout(m.remaining_secs);
            let inc_note = m
                .increment_secs
                .filter(|&i| i >= 0.5)
                .map(|i| format!("(+{}s)", i.round() as u32))
                .unwrap_or_default();
            let drop_markup = if let Some(prev) = m.prev_remaining_secs {
                let before_s = crate::clock_analysis::format_clock_readout(prev);
                let denom = m.initial_secs.unwrap_or_else(|| prev.max(m.remaining_secs)).max(1.0);
                let bf = (prev / denom).clamp(0.02, 1.0);
                let af = (m.remaining_secs / denom).clamp(0.02, 1.0);
                let (b_bg, b_brd, b_fg, b_bar) = sev_colors(prev, bf);
                let (a_bg, a_brd, a_fg, a_bar) = sev_colors(m.remaining_secs, af);
                format!(
                    "#clock_drop({}, {}, {}, {}, {bf:.3}, {af:.3}, \"{b_bg}\", \"{b_brd}\", \"{b_fg}\", \"{b_bar}\", \"{a_bg}\", \"{a_brd}\", \"{a_fg}\", \"{a_bar}\")",
                    typst_string(&before_s),
                    typst_string(&after_s),
                    typst_string(&spent_s),
                    typst_string(&inc_note),
                )
            } else {
                format!("spent #text({}) (rem #text({}))", typst_string(&spent_s), typst_string(&after_s))
            };
            if let Some(Some(svg_rel)) = moment_svgs.get(idx) {
                out.push_str(&format!(
                    "#block(breakable: false, [\n\
                     #grid(columns: (5.8cm, 1fr), column-gutter: 1.0em, align: top,\n\
                     [#image(\"{svg_rel}\", width: 5.8cm)],\n\
                     [#text(weight: \"bold\", size: 9.5pt, {})\\ \
                      #text(fill: rgb(\"#8a6d3b\"), weight: \"bold\", size: 8.5pt, {})#text(size: 8.5pt, fill: luma(80), {})\\ \
                      #v(0.4em)\n{drop_markup}\\ \
                      #v(0.4em)\n#text(size: 8.5pt, fill: luma(60), {})])\n\
                     ])\n#v(0.8em)\n",
                    typst_string(&heading),
                    typst_string(&m.tag_label),
                    typst_string(&format!("{extra_cx}{extra_wd}")),
                    typst_string(&m.note),
                ));
            } else {
                out.push_str(&format!(
                    "- #text(weight: \"bold\", {}) [#text({})] — spent {} (rem {}{}{}): #text({})\n",
                    typst_string(&heading),
                    typst_string(&m.tag_label),
                    spent_s,
                    after_s,
                    extra_cx,
                    extra_wd,
                    typst_string(&m.note),
                ));
            }
        }
    }

    fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(PrintBundle {
        source: path.to_path_buf(),
        diagrams,
    })
}

fn prepare_studio_diagram_dir(path: &Path, fallback_stem: &str) -> Result<(PathBuf, String)> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_stem);
    let folder_name = format!("{stem}_diagrams");
    let folder = parent.join(&folder_name);
    fs::create_dir_all(&folder)
        .with_context(|| format!("creating diagram folder {}", folder.display()))?;
    for entry in fs::read_dir(&folder).with_context(|| format!("reading {}", folder.display()))? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("diagram-") && name.ends_with(".svg") {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok((folder, folder_name))
}

/// Quote a string for Typst, escaping backslashes, quotes, and control
/// characters. Text inside a Typst string is never interpreted as markup.
fn typst_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

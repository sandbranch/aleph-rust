//! A node as Markdown, held to what Aleph writes (`tools/export.mts`), and as a Word file.

use aleph_core::export::{Block, Document, Run};
use aleph_core::inline::Style;
use aleph_core::org::Task;
use aleph_core::Workspace;
use serde_json::Value;
use std::io::Read;
use std::path::Path;

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn oracle() -> Value {
    serde_json::from_str(&std::fs::read_to_string(fixtures().join("export.json")).unwrap()).unwrap()
}

#[test]
fn a_node_reads_in_markdown_as_aleph_writes_it() {
    let oracle = oracle();
    let mut wrong = vec![];
    let mut seen = 0;
    for corpus in ["corpus", "trails"] {
        let ws = Workspace::open(&fixtures().join(corpus)).unwrap();
        for (id, theirs) in oracle["nodes"][corpus].as_object().unwrap() {
            let Some(k) = ws.find(id) else { continue };
            // Formulas are written as what they come to here, and as they stand there.
            let theirs = theirs.as_str().unwrap();
            if ws.subtree(k).iter().any(|k| { let b = ws.block(ws.shown(*k)); b.kind.as_deref() == Some("formula") || b.content.contains("{=") }) {
                continue;
            }
            // Days are named as a person reads them here, by their headings there; and ids that stand on
            // two headings are told apart otherwise, which a search for one of them shows.
            if ws.subtree(k).iter().any(|k| aleph_core::dates::read_day(&ws.block(*k).content).is_some()) || ["Typed once", "Everything about Ana"].contains(&ws.title(k).as_str()) {
                continue;
            }
            // A tag's Fields and a field's Options are no rows here, and a value that is a date no page.
            if matches!(ws.path_of(ws.root_of(k)), Some("tags.org" | "properties.org")) || ws.block(k).content.starts_with('<') {
                continue;
            }
            seen += 1;
            let ours = ws.document(k).markdown();
            if ours != theirs {
                wrong.push(format!("{id}\n--- here\n{ours}\n--- there\n{theirs}"));
            }
        }
    }
    assert!(seen > 160, "{seen}");
    assert!(wrong.is_empty(), "{} of {seen} differ:\n{}", wrong.len(), wrong.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn marks_and_escapes_are_alephs() {
    for c in oracle()["cases"].as_array().unwrap() {
        let b = &c["block"];
        let text = |k: &str| b[k].as_str().unwrap_or("").to_string();
        let runs = || -> Vec<Run> {
            let mark = |r: &Value, m: &str| r["marks"].as_array().unwrap().iter().any(|x| x == m);
            let of = |r: &Value| Style { bold: mark(r, "bold"), italic: mark(r, "italic"), underline: mark(r, "underline"), strike: mark(r, "strike"), highlight: mark(r, "highlight"), code: r["code"] == true, verbatim: false };
            b["runs"].as_array().unwrap().iter().map(|r| Run { text: r["text"].as_str().unwrap().into(), style: of(r), href: r["href"].as_str().map(Into::into) }).collect()
        };
        let block = match b["type"].as_str().unwrap() {
            "heading" => Block::Heading(3, runs(), Some(Task::Done)),
            "paragraph" => Block::Paragraph(runs(), None),
            "quote" => Block::Quote(runs()),
            "code" => Block::Code(text("text"), Some("rust".into())),
            _ => Block::Figure(text("label"), text("path")),
        };
        assert_eq!(Document { title: "T".into(), blocks: vec![block] }.markdown(), c["markdown"].as_str().unwrap(), "{b}");
    }
}

#[test]
fn a_word_file_holds_the_document() {
    let link = Run { text: "a & b".into(), href: Some("https://a.example/?x=1&y=2".into()), ..Run::default() };
    let bold = Run { text: "strong".into(), style: Style { bold: true, ..Style::default() }, href: None };
    let doc = Document { title: "Tide <table>".into(), blocks: vec![Block::Heading(2, vec![bold], Some(Task::Todo)), Block::Quote(vec![link]), Block::Code("one\n  two".into(), None)] };
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(doc.word().unwrap())).unwrap();
    let mut part = |name: &str| {
        let mut out = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
        out
    };
    let body = part("word/document.xml");
    for has in ["<w:pStyle w:val=\"Title\"/></w:pPr><w:r><w:rPr></w:rPr><w:t xml:space=\"preserve\">Tide &lt;table&gt;", "w:val=\"Heading2\"", "☐ ", "<w:b/></w:rPr><w:t xml:space=\"preserve\">strong", "<w:hyperlink r:id=\"link0\">", "preserve\">  two<"] {
        assert!(body.contains(has), "{has}\n{body}");
    }
    assert!(part("word/_rels/document.xml.rels").contains("Target=\"https://a.example/?x=1&amp;y=2\""));
}

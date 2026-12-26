//! A node written as a document, in Markdown or for Word: a row with rows
//! under it is a heading at its depth, a row with none a paragraph; tasks keep
//! their box, and code, quotes and figures their own look (Aleph's `packages/export`).

use crate::org::Task;
use crate::{Key, Workspace, inline, search};
use inline::{Style, Target};
use std::io::Write;

/// A stretch of text with one look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: Style,
    pub href: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(usize, Vec<Run>, Option<Task>),
    Paragraph(Vec<Run>, Option<Task>),
    Code(String, Option<String>),
    Quote(Vec<Run>),
    /// Its label, and the file's path.
    Figure(String, String),
}

pub struct Document {
    pub title: String,
    pub blocks: Vec<Block>,
}

/// A row placed under itself would run without end.
const DEEPEST: usize = 40;

/// Whether a file shows under its row: a picture, a PDF, a sound or a film.
fn is_figure(path: &str) -> bool {
    const SHOWN: [&str; 26] = [
        "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif", "heic", "tiff", "tif", "ico", "pdf", "mp3", "m4a", "wav", "ogg", "oga", "opus", "flac", "aac", "mp4", "mov", "webm", "m4v", "ogv",
    ];
    path.rsplit_once('.').is_some_and(|(_, e)| SHOWN.contains(&e.to_lowercase().as_str()))
}

fn runs(raw: &str) -> Vec<Run> {
    let pieces = inline::pieces(raw).into_iter();
    pieces.map(|p| Run { text: p.text, style: p.style, href: if let Some(Target::Web(url)) = p.link { Some(url) } else { None } }).collect()
}

fn plain(text: &str) -> Vec<Run> {
    vec![Run { text: text.to_string(), ..Run::default() }]
}

/// A title as a file's name.
pub fn file_name(title: &str) -> String {
    let safe: String = title.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    let name: String = safe.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    if name.trim().is_empty() { "Untitled".into() } else { name.trim().into() }
}

impl Workspace {
    pub fn document(&self, key: Key) -> Document {
        let key = self.shown(key);
        let mut blocks = vec![];
        self.write_under(key, 1, &mut vec![key], &mut blocks);
        Document { title: self.title(key), blocks }
    }

    fn write_under(&self, key: Key, depth: usize, path: &mut Vec<Key>, out: &mut Vec<Block>) {
        let b = self.block(key);
        let is_search = b.is_search();
        let rows = if is_search { search::run(self, key, b.query.as_deref().unwrap_or("{}")).unwrap_or_default() } else { self.rows(key).collect() };
        // A list's filter hides rows from the screen; a file without them would lack them unsaid.
        let mut view = self.view(key);
        if !is_search {
            view.filter = None;
        }
        let groups = self.in_view(key, rows.clone(), &view).unwrap_or(vec![(None, rows)]);
        for (label, rows) in groups {
            // A search's groups are headings over what they hold; a list's say nothing.
            let under = usize::from(is_search && label.is_some());
            if let Some(l) = label.filter(|_| is_search) {
                out.push(Block::Heading(depth, plain(&l), None));
            }
            for r in rows {
                self.write_row(self.shown(r), depth + under, is_search, path, out);
            }
        }
    }

    fn write_row(&self, node: Key, depth: usize, closed: bool, path: &mut Vec<Key>, out: &mut Vec<Block>) {
        let b = self.block(node);
        let mut under = vec![];
        if !closed && path.len() < DEEPEST && !path.contains(&node) && !b.is_search() {
            path.push(node);
            self.write_under(node, depth + 1, path, &mut under);
            path.pop();
        }
        if b.content.trim().is_empty() && b.note.is_empty() && under.is_empty() {
            return;
        }
        let text = self.shown_text(node);
        let pieces = inline::pieces(&text);
        out.push(if b.is_code() {
            let language = b.code_header.as_deref().and_then(|h| h.split_whitespace().next()).filter(|l| !l.starts_with([':', '-', '+']));
            Block::Code(b.content.clone(), language.map(str::to_string))
        } else if b.is_quote() {
            Block::Quote(runs(&text))
        } else if let [inline::Piece { text, link: Some(Target::File(path)), .. }] = &pieces[..]
            && is_figure(path)
        {
            Block::Figure(text.clone(), path.clone())
        } else {
            let runs = if b.is_search() { plain(&self.title(node)) } else { runs(&text) };
            if under.is_empty() { Block::Paragraph(runs, b.task) } else { Block::Heading(depth, runs, b.task) }
        });
        if !b.note.is_empty() {
            out.push(Block::Paragraph(runs(&b.note), None));
        }
        out.extend(under);
    }
}

// --- Markdown ----------------------------------------------------------------------

fn longest(text: &str, c: char) -> usize {
    text.split(|x| x != c).map(str::len).max().unwrap_or(0) / c.len_utf8()
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if r"\`*_[]<>~|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn address(url: &str) -> String {
    url.replace(' ', "%20").replace(')', "%29")
}

fn markdown_run(r: &Run) -> String {
    // A mark hugs its words: the spaces around stay outside it.
    let text = r.text.trim();
    if text.is_empty() {
        return r.text.clone();
    }
    let lead = &r.text[..r.text.len() - r.text.trim_start().len()];
    let trail = &r.text[r.text.trim_end().len()..];
    let mut out = if r.style.code {
        let ticks = "`".repeat(longest(text, '`') + 1);
        let gap = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
        format!("{ticks}{gap}{text}{gap}{ticks}")
    } else {
        escape(text)
    };
    let s = r.style;
    for (on, open, close) in [(s.bold, "**", "**"), (s.italic, "*", "*"), (s.underline, "<u>", "</u>"), (s.strike, "~~", "~~"), (s.highlight, "<mark>", "</mark>")] {
        if on {
            out = format!("{open}{out}{close}");
        }
    }
    if let Some(url) = &r.href {
        out = format!("[{out}]({})", address(url));
    }
    format!("{lead}{out}{trail}")
}

/// A paragraph that begins as Markdown's own marks do gets a backslash.
fn line_start(text: &str) -> String {
    let at = text.len() - text.trim_start().len();
    let rest = &text[at..];
    let ends = |s: &str| s.is_empty() || s.starts_with(char::is_whitespace);
    if rest.starts_with(['#', '>', '+', '-']) && ends(&rest[1..]) {
        return format!("{}\\{rest}", &text[..at]);
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && rest[digits..].starts_with(['.', ')']) && ends(&rest[digits + 1..]) {
        return format!("{}{}\\{}", &text[..at], &rest[..digits], &rest[digits..]);
    }
    text.to_string()
}

impl Document {
    pub fn markdown(&self) -> String {
        let of = |runs: &[Run]| runs.iter().map(markdown_run).collect::<String>();
        let mark = |t: &Option<Task>| match t {
            None => "",
            Some(Task::Done) => "[x] ",
            Some(Task::Todo) => "[ ] ",
        };
        let mut parts = vec![format!("# {}", of(&plain(&self.title)))];
        for b in &self.blocks {
            parts.push(match b {
                Block::Heading(level, runs, task) => format!("{} {}{}", "#".repeat((level + 1).min(6)), mark(task), of(runs)),
                Block::Paragraph(runs, None) => line_start(&of(runs)),
                Block::Paragraph(runs, task) => format!("- {}{}", mark(task), of(runs)),
                Block::Quote(runs) => of(runs).split('\n').map(|l| format!("> {l}").trim_end().to_string()).collect::<Vec<_>>().join("\n"),
                Block::Code(text, language) => {
                    let fence = "`".repeat((longest(text, '`') + 1).max(3));
                    format!("{fence}{}\n{text}\n{fence}", language.as_deref().unwrap_or(""))
                }
                Block::Figure(label, path) => format!("![{}]({})", escape(label), address(path)),
            });
        }
        parts.join("\n\n") + "\n"
    }

    // --- Word ----------------------------------------------------------------------

    /// The document as a Word file.
    pub fn word(&self) -> std::io::Result<Vec<u8>> {
        let mut links: Vec<String> = vec![];
        let mut body = paragraph("Title", "", &word_run(&Run { text: self.title.clone(), ..Run::default() }));
        for b in &self.blocks {
            let mut of = |runs: &[Run], task: &Option<Task>| {
                let mut out = match task {
                    None => String::new(),
                    Some(t) => word_run(&plain(if *t == Task::Done { "☑\u{fe0e} " } else { "☐ " })[0]),
                };
                for r in runs.iter().filter(|r| !r.text.is_empty()) {
                    // The links' addresses stand in a list of their own.
                    match r.href.as_deref() {
                        None => out += &word_run(r),
                        Some(url) => {
                            let n = links.iter().position(|l| l == url).unwrap_or_else(|| {
                                links.push(url.to_string());
                                links.len() - 1
                            });
                            out += &format!("<w:hyperlink r:id=\"link{n}\">{}</w:hyperlink>", word_run(r));
                        }
                    }
                }
                out
            };
            body += &match b {
                Block::Heading(level, runs, task) => paragraph(&format!("Heading{}", (*level).min(6)), "", &of(runs, task)),
                Block::Paragraph(runs, task) => paragraph("", "", &of(runs, task)),
                Block::Quote(runs) => {
                    let runs: Vec<Run> = runs.iter().cloned().map(|r| Run { style: Style { italic: true, ..r.style }, ..r }).collect();
                    paragraph("", "<w:ind w:left=\"720\"/>", &of(&runs, &None))
                }
                Block::Code(text, _) => text.split('\n').map(|l| paragraph("", "<w:spacing w:after=\"0\"/>", &word_run(&Run { text: l.into(), style: Style { code: true, ..Style::default() }, href: None }))).collect(),
                Block::Figure(label, path) => {
                    let text = if label.is_empty() { path } else { label };
                    paragraph("", "", &word_run(&Run { text: text.clone(), style: Style { italic: true, ..Style::default() }, href: None }))
                }
            };
        }
        let rels: String = links.iter().enumerate().map(|(n, url)| format!("<Relationship Id=\"link{n}\" Type=\"{REL}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>", xml(url))).collect();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let kind = zip::write::SimpleFileOptions::default();
        for (name, text) in [
            ("[Content_Types].xml", TYPES.to_string()),
            ("_rels/.rels", format!("{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"doc\" Type=\"{REL}/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"core\" Type=\"{PACKAGE}/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>")),
            ("docProps/core.xml", format!("{HEAD}<cp:coreProperties xmlns:cp=\"{PACKAGE}/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>", xml(&self.title))),
            ("word/_rels/document.xml.rels", format!("{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"styles\" Type=\"{REL}/styles\" Target=\"styles.xml\"/>{rels}</Relationships>")),
            ("word/styles.xml", styles()),
            ("word/document.xml", format!("{HEAD}<w:document xmlns:w=\"{WORD}\" xmlns:r=\"{REL}\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>")),
        ] {
            zip.start_file(name, kind)?;
            zip.write_all(text.as_bytes())?;
        }
        Ok(zip.finish()?.into_inner())
    }
}

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>";

/// Text for XML, without the signs it can't hold.
fn xml(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            c if c.is_control() && !matches!(c, '\t' | '\n') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

fn paragraph(style: &str, more: &str, runs: &str) -> String {
    let style = if style.is_empty() { String::new() } else { format!("<w:pStyle w:val=\"{style}\"/>") };
    format!("<w:p><w:pPr>{style}{more}</w:pPr>{runs}</w:p>")
}

fn word_run(r: &Run) -> String {
    let s = r.style;
    // In the order the format asks for.
    let look: String = [
        (s.code, "<w:rFonts w:ascii=\"Courier New\" w:hAnsi=\"Courier New\" w:cs=\"Courier New\"/>"),
        (s.bold, "<w:b/>"),
        (s.italic, "<w:i/>"),
        (s.strike, "<w:strike/>"),
        (s.highlight, "<w:highlight w:val=\"yellow\"/>"),
        (s.underline || r.href.is_some(), "<w:u w:val=\"single\"/>"),
    ]
    .iter()
    .filter(|l| l.0)
    .map(|l| l.1)
    .collect();
    let text = r.text.split('\n').map(|l| format!("<w:t xml:space=\"preserve\">{}</w:t>", xml(l))).collect::<Vec<_>>().join("<w:br/>");
    format!("<w:r><w:rPr>{look}</w:rPr>{text}</w:r>")
}

fn styles() -> String {
    let mut out = format!("{HEAD}<w:styles xmlns:w=\"{WORD}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>");
    let mut add = |id: &str, name: &str, level: Option<usize>, size: u32| {
        let level = level.map_or(String::new(), |l| format!("<w:outlineLvl w:val=\"{l}\"/>"));
        out += &format!("<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"80\"/>{level}</w:pPr><w:rPr><w:b/><w:sz w:val=\"{size}\"/></w:rPr></w:style>");
    };
    add("Title", "Title", None, 48);
    for (n, size) in [36, 30, 26, 24, 22, 22].into_iter().enumerate() {
        add(&format!("Heading{}", n + 1), &format!("heading {}", n + 1), Some(n), size);
    }
    out + "</w:styles>"
}

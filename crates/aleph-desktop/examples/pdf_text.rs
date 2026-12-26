//! A PDF's text as the viewer reads it: `cargo run --example pdf_text -- FILE`.
fn main() {
    let path = std::env::args().nth(1).expect("a file");
    let pdf = hayro::hayro_syntax::Pdf::new(std::fs::read(path).expect("it reads")).expect("a PDF");
    for i in 0..pdf.pages().len() {
        let l = aleph_desktop::pdf::letters(&pdf, i);
        println!("{}\n\u{c}", l.text(0, l.chars.len()));
        if !l.links.is_empty() {
            eprintln!("page {}: {} links, the first {:?}", i + 1, l.links.len(), l.links[0]);
        }
    }
}

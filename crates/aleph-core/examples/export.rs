//! Writes a node of a workspace to a file: `export FOLDER ID OUT.md|OUT.docx`.

fn main() -> std::io::Result<()> {
    let [folder, id, out] = std::env::args().skip(1).collect::<Vec<_>>().try_into().expect("a folder, an id and a file");
    let ws = aleph_core::Workspace::open(std::path::Path::new(&folder))?;
    let doc = ws.document(ws.find(&id).expect("a node with this id"));
    std::fs::write(&out, if out.ends_with(".docx") { doc.word()? } else { doc.markdown().into_bytes() })
}

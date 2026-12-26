//! Keeping a web page: its article held to what Aleph reads (`tools/article.mts`),
//! and a page kept from a server of this test's own.

use aleph_core::{Key, Workspace};
use aleph_desktop::app::Aleph;
use aleph_desktop::keep::{Parts, read_article};
use egui_kittest::Harness;
use std::io::{Read, Write};
use std::path::Path;

#[test]
fn an_article_reads_as_aleph_reads_it() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pages");
    let theirs: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("articles.json")).unwrap()).unwrap();
    for (name, a) in theirs.as_object().unwrap() {
        let ours = read_article(&std::fs::read_to_string(dir.join(name)).unwrap(), &format!("https://a.example/{name}"));
        let blocks: Vec<(u8, String)> = a["blocks"].as_array().unwrap().iter().map(|b| (b["level"].as_u64().unwrap() as u8, b["text"].as_str().unwrap().into())).collect();
        assert_eq!((ours.title.as_str(), ours.blocks), (a["title"].as_str().unwrap().split_whitespace().collect::<Vec<_>>().join(" ").as_str(), blocks), "{name}");
    }
}

/// Answers until the test ends; the address it is at, and every path asked.
fn serve(page: String) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let (seen, at) = (asked.clone(), base.clone());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut buf = [0; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let path = String::from_utf8_lossy(&buf[..n]).split_whitespace().nth(1).unwrap_or("").to_string();
            seen.lock().unwrap().push(path.clone());
            let (kind, body): (&str, Vec<u8>) = match path.as_str() {
                "/page" => ("text/html; charset=windows-1252", page.replace("BASE", &at).chars().map(|c| if c == 'é' { 0xe9 } else { c as u8 }).collect()),
                "/site.css" => ("text/css", b"p { color: teal } </style><script>alert(1)</script>".to_vec()),
                "/pixel.png" | "/large.png" => ("image/png", b"pixels".to_vec()),
                _ => ("", vec![]),
            };
            let status = if kind.is_empty() { "404 Not Found" } else { "200 OK" };
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&body);
        }
    });
    (base, asked)
}

#[test]
fn a_page_is_kept_with_a_copy_that_runs_nothing() {
    let long = "The café at the slipway opens when the tide does, and closes when the last boat is on its trailer, which in June can be close to midnight.";
    let page = format!(
        r#"<html><head><title>The café</title><base href="/"><link rel=stylesheet href="site.css"><link rel="stylesheet" href="file:///etc/hostname">
<meta http-equiv="Refresh" content="1;url=/away"></head><body onload="leak()"><article><h1>The café</h1><p>{long}</p><h2>Hours</h2><p>{long} {long}</p>
<img src="/pixel.png" onerror="leak()"><img src="data:," srcset="/small.png 100w, /large.png 900w"><img src="/missing.png"><img src="file:///etc/passwd">
<a href=" java	script:leak()">x</a><iframe srcdoc="<script>leak()</script>"></iframe><object data="/x.swf"></object><svg><script>leak()</script></svg></article><script>leak()</script></body></html>"#
    );
    let (base, asked) = serve(page);
    let dir = tempfile::tempdir().unwrap();
    let url = format!("{base}/page");
    std::fs::write(dir.path().join("home.org"), format!("#+title: Home\n* See [[{url}]]\n:PROPERTIES:\n:ID: r\n:END:\n")).unwrap();
    let ws = Workspace::open(dir.path()).unwrap();
    let mut h = Harness::builder().build_eframe(|cc| Aleph::new(&cc.egui_ctx, ws, false));
    h.run_steps(2);
    let ctx = h.ctx.clone();
    for n in 0..2 {
        h.state_mut().keep_page(&url, Parts { article: true, copy: true, archive: false }, &ctx);
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            h.step();
            if h.state().ws.kept_pages(&url).len() > n {
                break;
            }
        }
    }
    let ws = &h.state().ws;
    let pages = ws.kept_pages(&url);
    assert_eq!(pages.len(), 2, "{:?}", h.state().notice);
    let first = pages.iter().copied().find(|k| ws.title(*k) == "The café").unwrap();
    assert!(pages.iter().any(|k| ws.title(*k) == format!("The café ({})", aleph_core::dates::today().format("%-d %B %Y"))));
    // A heading holds what follows it.
    let rows: Vec<Key> = ws.rows(first).collect();
    let hours = rows.iter().copied().find(|k| ws.title(*k) == "Hours").unwrap();
    assert_eq!(ws.title(ws.rows(hours).next().unwrap()), format!("{long} {long}"));
    let fields: Vec<String> = ws.fields(first).into_iter().map(|f| f.name).collect();
    assert_eq!(fields, ["Address", "Kept", "Archived at", "Local copy", "Picture"]);
    assert_eq!(ws.tagged("page").len(), 2);

    let copy = std::fs::read_to_string(dir.path().join("assets/The café.html")).unwrap();
    assert!(dir.path().join("assets/The café-2.html").exists());
    let low = copy.to_lowercase();
    for bad in ["<script>leak", "leak()", "<iframe", "<object", "srcdoc", "onload", "onerror", "refresh", "file:", "</style><script"] {
        assert!(!low.contains(bad), "{bad} in {copy}");
    }
    assert!(copy.contains("script-src 'none'") && copy.contains("color: teal") && copy.contains("café"));
    assert_eq!(copy.matches("data:image/png;base64,").count(), 2, "{copy}");
    assert!(copy.contains(&format!("{base}/missing.png")));
    let asked = asked.lock().unwrap();
    assert!(asked.contains(&"/large.png".to_string()) && !asked.contains(&"/small.png".to_string()) && !asked.contains(&"/away".to_string()));

    // The fields are found by their role, whatever they are called.
    let app = h.state_mut();
    let address = app.ws.definitions().into_iter().find(|d| d.name == "Address").unwrap();
    app.ws.set_text(address.key, "Where from");
    app.done(None);
    assert_eq!(app.ws.kept_pages(&url).len(), 2);
}


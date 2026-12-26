//! What an app does through the tools, and what the files hold after it.

use aleph_core::Workspace;
use aleph_core::tools::{Desk, GUIDE, list};
use serde_json::{Value, json};
use std::path::Path;

fn sample() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let put = |path: &str, text: &str| {
        std::fs::create_dir_all(dir.path().join(path).parent().unwrap()).unwrap();
        std::fs::write(dir.path().join(path), text).unwrap();
    };
    put("home.org", "* Garden\n** Sow the beans\n** Sow the peas\n** Sow the peas\n* Reading\n** [[id:11111111-0000-4000-a000-000000000001][Middlemarch]]\n");
    put("library/2026-11.org", "* Middlemarch  :book:\n:PROPERTIES:\n:ID: 11111111-0000-4000-a000-000000000001\n:END:\nBegan it on the train\n");
    put("tags.org", "* book\n:PROPERTIES:\n:ID: 22222222-0000-4000-a000-000000000001\n:END:\n** Fields\n:PROPERTIES:\n:KIND: fields\n:END:\n*** [[id:33333333-0000-4000-a000-000000000001][Status]]\n* chore\n:PROPERTIES:\n:ID: 22222222-0000-4000-a000-000000000002\n:TASK: on\n:END:\n");
    put(
        "properties.org",
        "* Status\n:PROPERTIES:\n:ID: 33333333-0000-4000-a000-000000000001\n:TYPE: free\n:VALUES: fixed\n:MULTI: false\n:END:\n** Options\n:PROPERTIES:\n:KIND: options\n:END:\n*** To read\n*** Reading\n* Pages\n:PROPERTIES:\n:ID: 33333333-0000-4000-a000-000000000002\n:TYPE: number\n:MULTI: false\n:END:\n",
    );
    dir
}

struct App {
    dir: tempfile::TempDir,
    desk: Desk,
}

impl App {
    fn new() -> Self {
        let dir = sample();
        let desk = Desk::open(dir.path()).unwrap();
        Self { dir, desk }
    }

    fn try_it(&mut self, tool: &str, x: Value) -> Result<Value, String> {
        self.desk.run("Claude", tool, &x).map(|s| serde_json::from_str(&s).unwrap_or(Value::String(s)))
    }

    fn call(&mut self, tool: &str, x: Value) -> Value {
        self.try_it(tool, x).unwrap_or_else(|e| panic!("{tool}: {e}"))
    }

    fn file(&self, path: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(path)).unwrap_or_default()
    }

    fn id(&mut self, words: &str) -> String {
        self.call("search", json!({ "query": words }))[0]["id"].as_str().unwrap_or_else(|| panic!("no {words}")).to_string()
    }
}

fn all_files(dir: &Path) -> String {
    let ws = Workspace::open(dir).unwrap();
    ws.texts().into_values().collect()
}

#[test]
fn every_tool_is_listed_and_known() {
    let mut a = App::new();
    let before = all_files(a.dir.path());
    let tools = list();
    assert_eq!(tools.as_array().unwrap().len(), 22);
    for t in tools.as_array().unwrap() {
        let name = t["name"].as_str().unwrap();
        assert!(t["description"].is_string() && t["inputSchema"]["type"] == "object", "{name}");
        // Asked for nothing, a tool says what it needs, or answers; none is unknown.
        if let Err(e) = a.try_it(name, json!({})) {
            assert!(e.contains("is needed."), "{name}: {e}");
        }
    }
    let e = a.try_it("add_rows", json!({})).unwrap_err();
    assert!(e.contains("add_nodes replaced it"), "{e}");
    for word in GUIDE.split(|c: char| !(c.is_ascii_lowercase() || c == '_')).filter(|w| w.contains('_')) {
        assert!(tools.as_array().unwrap().iter().any(|t| t["name"] == word), "the guide names {word}");
    }
    assert_eq!(all_files(a.dir.path()), before, "reading writes nothing");
}

#[test]
fn a_node_is_read_with_what_it_holds() {
    let mut a = App::new();
    let id = a.id("middlemarch");
    let n = a.call("read_node", json!({ "id": &id[..8] }));
    assert_eq!((&n["text"], &n["tags"], &n["note"]), (&json!("Middlemarch"), &json!(["book"]), &json!("Began it on the train")));
    assert_eq!(n["properties"], json!({ "Status": [] }));
    let refs = a.call("references", json!({ "id": id }));
    assert_eq!(refs["places"][0]["path"], "Notebook › Reading");
    let home = a.call("read_node", json!({ "id": "home" }));
    assert_eq!(home["rows"][1]["rows"][0]["id"], id.as_str());
    let all = a.call("tags_and_properties", json!({}));
    assert_eq!(all["tags"][0], json!({ "name": "book", "nodes": 1, "properties": ["Status"] }));
    assert_eq!(all["properties"][0]["options"], json!(["To read", "Reading"]));
    let day = a.call("read_node", json!({ "id": "2026-12-03" }));
    assert_eq!(day["rows"], json!([]));
    assert!(!a.dir.path().join("calendar").exists(), "a day read is not made");
}

#[test]
fn a_row_with_no_id_keeps_the_one_an_app_was_told() {
    let mut a = App::new();
    let rows = a.call("read_node", json!({ "id": "home" }))["rows"][0].clone();
    let (first, second) = (rows["rows"][1]["id"].clone(), rows["rows"][2]["id"].clone());
    assert_ne!(first, second, "two that say the same are two");
    let garden = rows["id"].clone();
    a.call("edit_node", json!({ "id": garden, "text": "The garden" }));
    a.call("edit_node", json!({ "id": second, "text": "Sow the leeks", "note": "In March" }));
    let home = a.file("home.org");
    assert!(home.contains(&format!("** Sow the peas\n** Sow the leeks\n:PROPERTIES:\n:ID: {}\n", second.as_str().unwrap())), "{home}");
    assert!(home.contains(":CHANGED_BY: Claude\n") && home.contains("In March\n"), "{home}");
    assert_eq!(a.call("read_node", json!({ "id": first }))["text"], "Sow the peas");
}

#[test]
fn nodes_are_made_with_all_they_hold() {
    let mut a = App::new();
    let book = a.id("middlemarch");
    let made = a.call(
        "add_nodes",
        json!({ "parent": "2026-12-03", "nodes": [
            { "text": "Emma", "tags": ["Book"], "properties": { "status": "to read", "Pages": 474 }, "note": "From the library", "children": [{ "text": "Return it", "task": "open" }] },
            { "text": format!("[[id:{book}][Middlemarch]]") },
        ] }),
    );
    assert_eq!(made["made"].as_array().unwrap().len(), 3);
    assert_eq!((&made["made"][2]["id"], &made["made"][2]["newPlace"]), (&json!(book), &json!(true)));
    let day = a.call("read_node", json!({ "id": "2026-12-03" }));
    assert_eq!(day["date"], "2026-12-03");
    assert_eq!((&day["rows"][0]["text"], &day["rows"][0]["rows"][0]["task"], &day["rows"][1]["text"]), (&json!("Emma"), &json!("open"), &json!("Middlemarch")));
    let emma = a.call("read_node", json!({ "id": day["rows"][0]["id"] }));
    assert_eq!(emma["properties"], json!({ "Status": ["To read"], "Pages": ["474"] }));
    let text = all_files(a.dir.path());
    assert!(text.contains(":ORIGIN: mcp Claude\n") && text.contains("* Emma  :book:\n"), "{text}");
    assert!(!text.contains(":Book:"), "a tag is written as the workspace writes it");
}

#[test]
fn a_tool_that_fails_writes_nothing() {
    let mut a = App::new();
    let before = all_files(a.dir.path());
    let beans = a.id("beans");
    for (tool, x, why) in [
        ("add_nodes", json!({ "parent": "2026-12-03", "nodes": [{ "text": "Emma", "properties": { "Status": "Lost" } }] }), "is none of Status’s options: To read, Reading"),
        ("add_nodes", json!({ "parent": "2026-12-03", "nodes": [{ "text": "Emma", "properties": { "Mood": "Calm" } }] }), "no property named “Mood”"),
        ("add_nodes", json!({ "parent": "2026-13-03", "nodes": [{ "text": "Emma" }] }), "is no date in the Calendar"),
        ("add_nodes", json!({ "parent": "11111111-0000-4000-b", "nodes": [{ "text": "Emma" }] }), "no node has an id"),
        ("add_nodes", json!({ "parent": "22222222-0000-4000-a000-000000000001", "nodes": [{ "text": "Emma" }] }), "set up in Aleph"),
        ("move_node", json!({ "id": beans, "to": beans }), "under itself"),
        ("move_node", json!({ "id": beans, "to": "today", "from": "home" }), "has 0 places there"),
        ("delete_node", json!({ "id": "33333333-0000-4000-a000-000000000001" }), "in Aleph, not here"),
        ("set_property", json!({ "id": beans, "property": "Pages", "value": "many" }), "is no number"),
        ("add_search_node", json!({ "parent": "today", "query": { "kind": "all", "children": [{ "kind": "tag", "tags": ["film"] }, { "kind": "property", "key": "Pages", "op": "is" }] } }), "The search has 2 problems:\n- query.children[0].tags[0]: no tag named “film”"),
    ] {
        let e = a.try_it(tool, x).unwrap_err();
        assert!(e.contains(why), "{tool}: {e}");
        assert_eq!(all_files(a.dir.path()), before, "{tool}: {why}");
    }
    assert!(!a.dir.path().join("calendar").exists());
}

#[test]
fn nodes_are_changed_moved_ticked_and_deleted() {
    let mut a = App::new();
    let (beans, reading, book) = (a.id("beans"), a.id("reading"), a.id("middlemarch"));
    a.call("move_node", json!({ "id": beans, "to": reading, "at": "first" }));
    a.call("tag", json!({ "id": beans, "tag": "#chore" }));
    a.call("tick", json!({ "id": beans }));
    let n = a.call("read_node", json!({ "id": beans }));
    assert_eq!((&n["task"], &n["tags"]), (&json!("done"), &json!(["chore"])));
    assert_eq!(a.call("read_node", json!({ "id": reading }))["rows"][0]["id"], beans.as_str());
    a.call("untick", json!({ "id": beans }));
    a.call("untag", json!({ "id": beans, "tag": "chore" }));
    a.call("set_property", json!({ "id": book, "property": "Status", "value": "Reading" }));
    a.call("set_property", json!({ "id": book, "property": "Lent to", "value": "Ana" }));
    a.call("set_property", json!({ "id": book, "property": "Lent to", "node": beans }));
    assert_eq!(a.call("read_node", json!({ "id": book }))["properties"], json!({ "Status": ["Reading"], "Lent to": ["Ana", { "node": beans, "text": "Sow the beans" }] }));
    assert_eq!(a.call("property_values", json!({ "property": "status" })), json!([{ "value": "Reading", "nodes": 1 }]));
    a.call("clear_property", json!({ "id": book, "property": "Status" }));
    assert_eq!(a.call("read_node", json!({ "id": book }))["properties"]["Status"], json!([]));
    a.call("delete_node", json!({ "id": beans }));
    assert!(a.try_it("read_node", json!({ "id": beans })).is_err());
    assert!(a.file(".aleph/trash.org").contains("Sow the beans"));
}

#[test]
fn a_search_node_is_made_read_and_changed() {
    let mut a = App::new();
    let asked = json!({ "kind": "any", "children": [{ "kind": "tag", "tags": ["#Book"] }, { "kind": "all", "children": [{ "kind": "task", "state": "open" }, { "kind": "property", "key": "status", "op": "eq", "values": ["reading"] }] }] });
    let s = a.call("add_search_node", json!({ "parent": "home", "title": "To read", "query": asked }));
    assert_eq!((&s["total"], &s["rows"][0]["text"], &s["rows"][0]["path"]), (&json!(1), &json!("Middlemarch"), &json!("Library")));
    assert_eq!(s["search"]["children"][0], json!({ "kind": "tag", "op": "has-any", "tags": ["book"] }));
    // What it reads, it takes.
    let again = a.call("edit_search_node", json!({ "id": s["id"], "query": s["search"] }));
    assert_eq!(again["search"], s["search"]);
    let peas = a.call("edit_search_node", json!({ "id": s["id"], "query": { "kind": "text", "text": "sow peas" } }));
    assert_eq!(peas["total"], 2);
    assert_eq!(a.call("read_search_node", json!({ "id": s["id"], "offset": 1, "limit": 1 }))["more"], false);
    let beans = a.id("beans");
    assert!(a.try_it("read_search_node", json!({ "id": beans })).unwrap_err().contains("is no search node"));
}

#[test]
fn what_an_open_window_writes_meanwhile_is_kept() {
    let mut a = App::new();
    let beans = a.id("beans");
    let mut window = Workspace::open(a.dir.path()).unwrap();
    let home = window.home();
    window.insert(home, 0, "Typed in the window");
    window.commit(None);
    a.call("edit_node", json!({ "id": beans, "text": "Sow the broad beans" }));
    window.save().unwrap();
    let text = a.file("home.org");
    assert!(text.contains("* Typed in the window\n") && text.contains("** Sow the broad beans\n"), "{text}");
    assert_eq!(a.call("read_node", json!({ "id": "home" }))["rows"][0]["text"], "Typed in the window");
}

#[test]
fn a_persons_first_edit_takes_the_apps_mark_off() {
    let mut a = App::new();
    let beans = a.id("beans");
    a.call("edit_node", json!({ "id": beans, "text": "Sow beans" }));
    a.call("add_nodes", json!({ "parent": "home", "nodes": [{ "text": "From an app" }] }));
    let mut ws = Workspace::open(a.dir.path()).unwrap();
    for (says, now) in [("Sow beans", "Sow more beans"), ("From an app", "Mine")] {
        let k = ws.keys().find(|k| ws.block(*k).content == says).unwrap();
        ws.set_text(k, now);
    }
    ws.commit(None);
    ws.save().unwrap();
    let text = a.file("home.org");
    assert!(!text.contains("CHANGED_BY") && text.contains(":ORIGIN: mcp Claude, edited\n"), "{text}");
}

#[test]
fn the_protocol_is_spoken_a_line_at_a_time() {
    let dir = sample();
    let asked = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","clientInfo":{"name":"claude-code","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "not JSON",
        r#"{"jsonrpc":"2.0","id":"two","method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"add_nodes","arguments":{"parent":"today","nodes":[{"text":"Hello"}]}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"read_node","arguments":{"id":"short"}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"resources/list"}"#,
    ];
    let mut out = vec![];
    aleph_core::tools::serve(dir.path(), asked.join("\n").as_bytes(), &mut out).unwrap();
    let said: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(said.len(), 6);
    assert_eq!(said[0]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(said[1]["error"]["code"], -32700);
    assert_eq!((&said[2]["id"], said[2]["result"]["tools"].as_array().unwrap().len()), (&json!("two"), 22));
    assert!(said[3]["result"].get("isError").is_none());
    assert_eq!(said[4]["result"]["isError"], true);
    assert_eq!(said[5]["error"]["code"], -32601);
    assert!(all_files(dir.path()).contains(":ORIGIN: mcp Claude Code\n"));
}

/// What one request gets back: the status, and what it says.
fn ask(at: std::net::SocketAddr, request: &str) -> (u16, Value) {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(at).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut said = String::new();
    s.read_to_string(&mut said).unwrap();
    let (head, body) = said.split_once("\r\n\r\n").unwrap_or_else(|| panic!("no answer to {request}: {said}"));
    (head.split(' ').nth(1).unwrap().parse().unwrap(), serde_json::from_str(body).unwrap())
}

#[test]
fn a_script_reaches_the_tools_with_the_token_alone() {
    let dir = sample();
    let token = aleph_core::tools::http::token().unwrap();
    assert_ne!(token, aleph_core::tools::http::token().unwrap());
    let api = aleph_core::tools::http::Api::start(dir.path(), &token, 0).unwrap();
    assert!(api.at.ip().is_loopback());
    let get = |path: &str, token: &str| ask(api.at, &format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\n\r\n"));
    let post = |path: &str, head: &str, body: &str| ask(api.at, &format!("POST {path} HTTP/1.1\r\nHost: localhost\r\nauthorization: bearer {token}\r\n{head}Content-Length: {}\r\n\r\n{body}", body.len()));

    // No token, a wrong one and part of the right one all get nothing, and change nothing.
    let before = all_files(dir.path());
    let add = r#"{"parent":"notebook","text":"Water the beans"}"#;
    for auth in [String::new(), "Authorization: Bearer x\r\n".into(), format!("Authorization: Bearer {}\r\n", &token[..63]), format!("Authorization: Basic {token}\r\n")] {
        let (status, said) = ask(api.at, &format!("POST /tools/add_nodes HTTP/1.1\r\n{auth}Content-Length: {}\r\n\r\n{add}", add.len()));
        assert_eq!((status, said["error"].is_string()), (401, true));
    }
    assert_eq!(all_files(dir.path()), before);

    assert_eq!(get("/tools", &token), (200, list()));
    assert_eq!(get("/guide?x=1", &token).1["guide"], GUIDE);
    assert_eq!(get("/", &token).0, 404);
    let (status, said) = post("/tools/search", "", r#"{"query":"beans"}"#);
    assert_eq!(status, 200);
    assert!(said["text"].as_str().unwrap().contains("Sow the beans"));
    assert_eq!(post("/tools/search", "", "{").0, 400);
    assert_eq!(post("/tools/search", "", "[]").0, 400);
    assert_eq!(post("/tools/no_such_tool", "", "").0, 400);
    assert_eq!(ask(api.at, &format!("POST /tools/search HTTP/1.1\r\nAuthorization: Bearer {token}\r\nContent-Length: 999999999\r\n\r\n")).0, 413);
    assert_eq!(ask(api.at, "nonsense\r\n\r\n").0, 400);
    // Off, it answers nobody, and its port is free at once for the next.
    let at = api.at;
    drop(api);
    let next = aleph_core::tools::http::Api::start(dir.path(), "another", at.port()).unwrap();
    assert_eq!(ask(next.at, &format!("GET /tools HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n")).0, 401);
}

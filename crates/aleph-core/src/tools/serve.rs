//! The Model Context Protocol on a program's input and output: one JSON-RPC
//! message a line, as Aleph's `aleph-mcp` speaks it.

use super::{Desk, GUIDE, list};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::Path;

/// The version answered to a client that names none.
const PROTOCOL: &str = "2025-06-18";

/// Clients by the name a node they write will say.
const NAMES: [(&str, &str); 6] = [("claude-ai", "Claude"), ("claude-code", "Claude Code"), ("cursor", "Cursor"), ("cursor-vscode", "Cursor"), ("windsurf", "Windsurf"), ("zed", "Zed")];

/// Answers an app until it closes its end.
pub fn serve(dir: &Path, input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut desk = None;
    let mut app = "An app".to_string();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(m) => answer(dir, &mut desk, &mut app, &m),
            Err(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } })),
        };
        if let Some(a) = answer {
            writeln!(output, "{a}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn answer(dir: &Path, desk: &mut Option<Desk>, app: &mut String, m: &Value) -> Option<Value> {
    // A message with no id is a notice, and gets no answer.
    let id = m.get("id")?;
    let params = &m["params"];
    let result = match m["method"].as_str().unwrap_or("") {
        "initialize" => {
            let client = &params["clientInfo"];
            let name = client["name"].as_str().unwrap_or("");
            let said = NAMES.iter().find(|n| n.0 == name).map(|n| n.1).or(client["title"].as_str()).unwrap_or(name);
            // It is written in the files, on a line of its own.
            let said: String = said.chars().filter(|c| !c.is_control()).take(60).collect();
            if !said.trim().is_empty() {
                *app = said.trim().to_string();
            }
            json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "aleph-rust", "version": env!("CARGO_PKG_VERSION") },
                "instructions": GUIDE,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": list() }),
        "tools/call" => {
            let nothing = json!({});
            let given = params.get("arguments").filter(|a| a.is_object()).unwrap_or(&nothing);
            let said = call(dir, desk, app, params["name"].as_str().unwrap_or(""), given);
            let failed = said.is_err();
            let mut r = json!({ "content": [{ "type": "text", "text": said.unwrap_or_else(|e| e) }] });
            if failed {
                r["isError"] = json!(true);
            }
            r
        }
        other => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("No method {other}") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn call(dir: &Path, desk: &mut Option<Desk>, app: &str, tool: &str, given: &Value) -> Result<String, String> {
    if desk.is_none() {
        *desk = Some(Desk::open(dir).map_err(|e| format!("The workspace at {} couldn't be opened: {e}", dir.display()))?);
    }
    desk.as_mut().expect("opened just now").run(app, tool, given)
}

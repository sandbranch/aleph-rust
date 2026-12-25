//! Edits inside a code block, after `packages/desktop/src/lib/code-edit.ts`:
//! the code as characters, and the selection as two places in it.

/// The code after an edit, and the selection in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edited {
    pub code: String,
    pub start: usize,
    pub end: usize,
}

fn line_start(code: &[char], at: usize) -> usize {
    code[..at].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1)
}

/// The lines a selection touches; one it only reaches the start of is left out.
fn touched(code: &[char], start: usize, end: usize) -> Vec<usize> {
    let last = if end > start && end == line_start(code, end) { end - 1 } else { end };
    let first = line_start(code, start);
    std::iter::once(first).chain((first..last).filter(|i| code[*i] == '\n').map(|i| i + 1)).collect()
}

/// A tab when the code indents with tabs, else its smallest run of two leading
/// spaces or more, else the language's habit.
pub fn unit(code: &str, language: &str) -> String {
    let lines = || code.lines().filter(|l| !l.trim().is_empty());
    let smallest = lines().map(|l| l.len() - l.trim_start_matches(' ').len()).filter(|n| *n >= 2).min();
    match smallest {
        Some(n) => " ".repeat(n.min(8)),
        None if lines().any(|l| l.starts_with('\t')) => "\t".into(),
        None => match language.to_lowercase().as_str() {
            "python" | "py" | "python3" => "    ",
            "go" | "golang" => "\t",
            _ => "  ",
        }
        .into(),
    }
}

fn replace(code: &[char], start: usize, end: usize, text: &str) -> Edited {
    let at = start + text.chars().count();
    Edited { code: code[..start].iter().copied().chain(text.chars()).chain(code[end..].iter().copied()).collect(), start: at, end: at }
}

/// Enter: the new line takes the indent of the one it leaves. A line that
/// holds only its indent gives it to the new line and is left empty.
pub fn newline(code: &str, start: usize, end: usize) -> Edited {
    let c: Vec<char> = code.chars().collect();
    let from = line_start(&c, start);
    let indent: String = c[from..start].iter().take_while(|c| matches!(c, ' ' | '\t')).collect();
    let n = indent.chars().count();
    if start == end && n > 0 && from + n == start && c.get(end).is_none_or(|c| *c == '\n') {
        let mut out = replace(&c, from, end, &format!("\n{indent}"));
        out.start = from + 1 + n;
        out.end = out.start;
        return out;
    }
    replace(&c, start, end, &format!("\n{indent}"))
}

/// Tab: spaces up to the next stop, or an indent on each selected line.
pub fn indent(code: &str, start: usize, end: usize, unit: &str) -> Edited {
    let c: Vec<char> = code.chars().collect();
    if !c[start..end].contains(&'\n') {
        let column = start - line_start(&c, start);
        let text = if unit == "\t" { unit.to_string() } else { " ".repeat(unit.len() - column % unit.len()) };
        return replace(&c, start, end, &text);
    }
    let lines = touched(&c, start, end);
    let mut out = c;
    for s in lines.iter().rev() {
        out.splice(*s..*s, unit.chars());
    }
    let n = unit.chars().count();
    Edited { code: out.into_iter().collect(), start: start + n, end: end + n * lines.len() }
}

/// Shift+Tab: one indent off each line the selection touches, or what it has.
pub fn outdent(code: &str, start: usize, end: usize, unit: &str) -> Edited {
    let mut out: Vec<char> = code.chars().collect();
    let (mut a, mut b) = (start, end);
    for s in touched(&out, start, end).into_iter().rev() {
        let spaces = out[s..].iter().take_while(|c| **c == ' ').count();
        let cut = if out.get(s) == Some(&'\t') { 1 } else { spaces.min(if unit == "\t" { 4 } else { unit.len() }) };
        out.drain(s..s + cut);
        a -= if start > s { cut.min(start - s) } else { 0 };
        b -= if end > s { cut.min(end - s) } else { 0 };
    }
    Edited { code: out.into_iter().collect(), start: a, end: b }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_keep_and_change_their_indent() {
        let e = newline("if x:\n    a", 11, 11);
        assert_eq!((e.code.as_str(), e.start), ("if x:\n    a\n    ", 16));
        let e = newline(&e.code, 16, 16);
        assert_eq!((e.code.as_str(), e.start), ("if x:\n    a\n\n    ", 17), "a line of nothing but its indent is left empty");
        assert_eq!(unit("a\n  b\n    c", ""), "  ");
        assert_eq!(unit("a\n\tb", "python"), "\t");
        assert_eq!(indent("abc", 1, 1, "    ").code, "a   bc");
        let e = indent("a\nb\nc", 0, 3, "  ");
        assert_eq!((e.code.as_str(), e.start, e.end), ("  a\n  b\nc", 2, 7));
        let e = outdent(&e.code, e.start, e.end, "  ");
        assert_eq!((e.code.as_str(), e.start, e.end), ("a\nb\nc", 0, 3));
    }
}

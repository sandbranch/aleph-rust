//! Colors for a code block: its words, strings, numbers and comments told apart
//! by a few rules a language, enough to read by. No grammar is loaded for it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Plain,
    Word,
    Text,
    Number,
    Comment,
    Name,
    /// What the language itself brings, called by name.
    Known,
    /// What a function is given, where it is made.
    Given,
}

const PYTHON_BRINGS: &str = "abs all any bool bytes dict dir divmod enumerate filter float format frozenset getattr hasattr hash hex id input int isinstance iter len list map max min next object open ord pow print range repr reversed round set setattr slice sorted str sum super tuple type vars zip";

struct Rules {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    words: &'static str,
}

const C_LIKE: &str = "auto break case char class const continue default delete do double else enum extern false float for goto if inline int long namespace new nullptr private protected public return short signed sizeof static struct switch template this throw true try typedef union unsigned using virtual void volatile while bool NULL";

fn rules(language: &str) -> Option<Rules> {
    let c = |words| Rules { line: &["//"], block: Some(("/*", "*/")), quotes: "\"'", words };
    Some(match language.to_lowercase().as_str() {
        "sh" | "shell" | "bash" | "zsh" => Rules { line: &["#"], block: None, quotes: "\"'", words: "case do done elif else esac exit export fi for function if in local return set shift then trap until while" },
        "c" | "c++" | "cpp" => c(C_LIKE),
        "java" => c("abstract boolean break byte case catch char class const continue default do double else enum extends false final finally float for if implements import instanceof int interface long new null package private protected public record return short static super switch synchronized this throw throws true try var void volatile while"),
        "js" | "javascript" | "jsx" | "node" | "ts" | "typescript" | "tsx" => Rules {
            quotes: "\"'`",
            ..c("abstract any as async await boolean break case catch class const continue debugger default delete do else enum export extends false finally for from function get if implements import in instanceof interface keyof let never new null number of private protected public readonly return set static string super switch this throw true try type typeof undefined unknown var void while yield")
        },
        "go" | "golang" => Rules { quotes: "\"'`", ..c("break case chan const continue default defer else fallthrough false for func go goto if import interface map nil package range return select struct switch true type var") },
        "rust" | "rs" => Rules { quotes: "\"", ..c("as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while") },
        "css" => Rules { line: &[], ..c("important media import supports keyframes") },
        "python" | "py" | "python3" => Rules { line: &["#"], block: None, quotes: "\"'", words: "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return self try while with yield" },
        "sql" | "sqlite" | "postgresql" | "mysql" => Rules {
            line: &["--"],
            quotes: "'\"",
            ..c("add all alter and as asc between by case create cross delete desc distinct drop else end exists foreign from full group having if in index inner insert into is join key left like limit not null on or order outer primary references right select set table then union unique update values view when where with")
        },
        "emacs-lisp" | "elisp" | "lisp" => Rules { line: &[";"], block: None, quotes: "\"", words: "and cond defcustom defmacro defun defvar if interactive lambda let nil not or progn provide quote require save-excursion setq t unless use-package when while" },
        "json" | "yaml" | "yml" => Rules { line: &["#"], block: None, quotes: "\"'", words: "false no null true yes" },
        "html" | "xml" | "svg" => Rules { line: &[], block: Some(("<!--", "-->")), quotes: "\"", words: "" },
        _ => return None,
    })
}

/// The runs of a code block's text; plain when its language isn't one of these.
pub fn tokens<'a>(code: &'a str, language: &str) -> Vec<(&'a str, Token)> {
    let Some(r) = rules(language) else { return vec![(code, Token::Plain)] };
    let sql = language.to_lowercase().contains("sql");
    let mut out: Vec<(&str, Token)> = vec![];
    let python = language.to_lowercase().starts_with("py");
    // In Python: after `def`, and how deep in what the function is given.
    let (mut making, mut depth) = (false, 0usize);
    let mut at = 0;
    while let Some(c) = code[at..].chars().next() {
        let rest = &code[at..];
        // A `#` inside a word or a `$#` is no comment.
        let fresh = at == 0 || !code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '$');
        let (len, token) = if r.line.iter().any(|l| rest.starts_with(l) && (*l != "#" || fresh)) {
            (rest.find('\n').unwrap_or(rest.len()), Token::Comment)
        } else if let Some((open, close)) = r.block.filter(|b| rest.starts_with(b.0)) {
            (rest[open.len()..].find(close).map_or(rest.len(), |i| open.len() + i + close.len()), Token::Comment)
        } else if r.quotes.contains(c) {
            (string(rest, c, language), Token::Text)
        } else if c.is_ascii_digit() {
            (rest.find(|c: char| !c.is_alphanumeric() && c != '.' && c != '_').unwrap_or(rest.len()), Token::Number)
        } else if c.is_alphabetic() || c == '_' {
            let n = rest.find(|c: char| !c.is_alphanumeric() && c != '_' && !(c == '-' && language.contains("lisp"))).unwrap_or(rest.len());
            let word = &rest[..n];
            let known = r.words.split(' ').any(|w| if sql { w.eq_ignore_ascii_case(word) } else { w == word });
            let token = if known {
                Token::Word
            } else if depth > 0 {
                Token::Given
            } else if !rest[n..].starts_with('(') {
                Token::Plain
            } else if !python || making {
                Token::Name
            } else if PYTHON_BRINGS.split(' ').any(|w| w == word) {
                Token::Known
            } else {
                Token::Plain
            };
            making = python && (word == "def" || (making && token == Token::Name));
            (n, token)
        } else {
            match c {
                '(' if making || depth > 0 => (making, depth) = (false, depth + 1),
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            let inside = depth > 0 && !matches!(c, '(' | ')');
            (c.len_utf8(), if inside { Token::Given } else { Token::Plain })
        };
        match out.last_mut() {
            Some((text, t)) if *t == token => {
                let from = at - text.len();
                *text = &code[from..at + len];
            }
            _ => out.push((&code[at..at + len], token)),
        }
        at += len;
    }
    out
}

/// How long a string is: to its closing quote, or to the line's end when it has none.
fn string(rest: &str, quote: char, language: &str) -> usize {
    let triple: String = [quote; 3].iter().collect();
    if language.starts_with("py") && rest.starts_with(&triple) {
        return rest[3..].find(&triple).map_or(rest.len(), |i| i + 6);
    }
    let mut escaped = false;
    for (i, c) in rest.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '\n' if quote != '`' => return i,
            c if c == quote => return i + c.len_utf8(),
            _ => {}
        }
    }
    rest.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_told_apart_and_none_of_it_is_lost() {
        let code = "def f(x):\n    \"\"\"Says\n    more\"\"\"\n    return x + 1.5 # a 'note'\n";
        let t = tokens(code, "python");
        assert_eq!(t.iter().map(|t| t.0).collect::<String>(), code);
        let of = |k: Token| t.iter().filter(|t| t.1 == k).map(|t| t.0).collect::<Vec<_>>();
        assert_eq!(of(Token::Word), ["def", "return"]);
        assert_eq!(of(Token::Name), ["f"]);
        assert_eq!(of(Token::Number), ["1.5"]);
        assert_eq!(of(Token::Comment), ["# a 'note'"]);
        for (code, language) in [("'unclosed\nnext", "js"), ("é/*ü", "c"), ("`a\nb` é\\", "ts"), ("\"\\", "rust"), ("$# é", "sh")] {
            assert_eq!(tokens(code, language).iter().map(|t| t.0).collect::<String>(), code);
        }
    }
}

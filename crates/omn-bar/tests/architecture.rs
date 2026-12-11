//! The layer rule, checked against every source file.
//!
//! `runtime -> bar -> modules -> (ui, desktop) -> (theme, i18n)`. A file may import its own
//! layer or anything below it; `theme` and `i18n` are the base and import nothing above them.
//! The scanner looks at every `crate::`/`super::` path, inside and outside `use`, resolves
//! reexports, and keeps a short list of exceptions that can only shrink.

// Fixture and scanner helpers are test scaffolding: a broken tree should fail the test loudly.
#![allow(clippy::expect_used)]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------------------------
// Layers
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Layer {
    Runtime,
    Bar,
    Modules,
    Components,
    Base,
}

fn layer_of(module: &[String]) -> Option<Layer> {
    match module.first().map(String::as_str) {
        None | Some("runtime") => Some(Layer::Runtime),
        Some("bar") => Some(Layer::Bar),
        Some("modules") => Some(Layer::Modules),
        Some("ui" | "desktop") => Some(Layer::Components),
        Some("theme" | "i18n") => Some(Layer::Base),
        Some(_) => None,
    }
}

fn label_of(module: &[String]) -> &'static str {
    match module.first().map(String::as_str) {
        None | Some("runtime") => "runtime",
        Some("bar") => "bar",
        Some("modules") => "modules",
        Some("ui") => "ui",
        Some("desktop") => "desktop",
        Some("theme") => "theme",
        Some("i18n") => "i18n",
        Some(_) => "unknown",
    }
}

// ---------------------------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Eq, PartialEq)]
enum Tok {
    Ident(String),
    PathSep,
    Open,
    Close,
    Paren(char),
    Semi,
    Comma,
    Star,
    Other,
}

#[derive(Clone, Debug)]
struct Token {
    tok: Tok,
    offset: usize,
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if is_ident_start(byte) {
            let start = i;
            while i < bytes.len() && is_ident_byte(bytes[i]) {
                i += 1;
            }
            tokens.push(Token {
                tok: Tok::Ident(source[start..i].to_owned()),
                offset: start,
            });
            continue;
        }
        let offset = i;
        let tok = match byte {
            b':' if bytes.get(i + 1) == Some(&b':') => {
                i += 1;
                Tok::PathSep
            }
            b'{' => Tok::Open,
            b'}' => Tok::Close,
            b'(' => Tok::Paren('('),
            b')' => Tok::Paren(')'),
            b';' => Tok::Semi,
            b',' => Tok::Comma,
            b'*' => Tok::Star,
            _ => Tok::Other,
        };
        tokens.push(Token { tok, offset });
        i += 1;
    }
    tokens
}

// ---------------------------------------------------------------------------------------------
// Source stripping: comments and literals become spaces, newlines and offsets stay put.
// ---------------------------------------------------------------------------------------------

fn blank(out: &mut [u8], i: usize) {
    if out[i] != b'\n' {
        out[i] = b' ';
    }
}

fn raw_string_len(bytes: &[u8], i: usize) -> Option<usize> {
    // `r"..."`, `r#"..."#`, `br"..."`, `br#"..."#`; returns the length of the whole literal.
    if i > 0 && is_ident_byte(bytes[i - 1]) {
        return None;
    }
    let (mut j, byte_prefix) = match bytes.get(i) {
        Some(b'r') => (i + 1, false),
        Some(b'b') if bytes.get(i + 1) == Some(&b'r') => (i + 2, true),
        _ => return None,
    };
    let _ = byte_prefix;
    let mut hashes = 0;
    while bytes.get(j) == Some(&b'#') {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j) != Some(&b'"') {
        return None;
    }
    j += 1;
    let closing = format!("\"{}", "#".repeat(hashes));
    let rest = &bytes[j..];
    let found = rest
        .windows(closing.len())
        .position(|window| window == closing.as_bytes())?;
    Some(j + found + closing.len() - i)
}

fn strip(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                blank(&mut out, i);
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 0;
            while i < bytes.len() {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    blank(&mut out, i);
                    blank(&mut out, i + 1);
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    blank(&mut out, i);
                    blank(&mut out, i + 1);
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, i);
                    i += 1;
                }
            }
            continue;
        }
        if let Some(len) = raw_string_len(bytes, i) {
            for offset in i..i + len {
                blank(&mut out, offset);
            }
            i += len;
            continue;
        }
        if bytes[i] == b'b' && matches!(bytes.get(i + 1), Some(b'"' | b'\'')) {
            let quote = bytes[i + 1];
            let start = i;
            i += 2;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            for offset in start..i.min(bytes.len()) {
                blank(&mut out, offset);
            }
            continue;
        }
        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            for offset in start..i.min(bytes.len()) {
                blank(&mut out, offset);
            }
            continue;
        }
        if bytes[i] == b'\'' {
            // A char literal closes on its third byte (or after an escape); a lifetime does not.
            if bytes.get(i + 1) == Some(&b'\\') {
                let mut j = i + 3;
                while j < bytes.len() && bytes[j] != b'\'' {
                    j += 1;
                }
                if j < bytes.len() {
                    for offset in i..=j {
                        blank(&mut out, offset);
                    }
                    i = j + 1;
                    continue;
                }
            } else if bytes.get(i + 2) == Some(&b'\'') {
                for offset in i..=i + 2 {
                    blank(&mut out, offset);
                }
                i += 3;
                continue;
            }
        }
        i += 1;
    }
    String::from_utf8(out).expect("the stripped source stays UTF-8")
}

// ---------------------------------------------------------------------------------------------
// Module paths and inline modules
// ---------------------------------------------------------------------------------------------

fn module_of_rel(rel: &str) -> Vec<String> {
    let mut parts: Vec<String> = rel.split('/').map(str::to_owned).collect();
    let file = parts.pop().expect("a file name");
    if file == "main.rs" {
        return Vec::new();
    }
    if file != "mod.rs" {
        parts.push(file.trim_end_matches(".rs").to_owned());
    }
    parts
}

#[derive(Clone, Debug)]
struct InlineModule {
    start: usize,
    end: usize,
    path: Vec<String>,
}

fn inline_modules(tokens: &[Token], file_module: &[String]) -> Vec<InlineModule> {
    let mut out = Vec::new();
    let mut pending: HashMap<usize, Vec<String>> = HashMap::new();
    let mut stack: Vec<(Option<Vec<String>>, usize)> = Vec::new();
    let mut current = file_module.to_vec();
    for (index, token) in tokens.iter().enumerate() {
        if matches!(&token.tok, Tok::Ident(name) if name == "mod") {
            let name = match tokens.get(index + 1).map(|t| &t.tok) {
                Some(Tok::Ident(name)) => name.clone(),
                _ => continue,
            };
            if matches!(tokens.get(index + 2).map(|t| &t.tok), Some(Tok::Open)) {
                let mut path = current.clone();
                path.push(name);
                pending.insert(index + 2, path);
            }
        }
        match &token.tok {
            Tok::Open => {
                if let Some(path) = pending.remove(&index) {
                    stack.push((Some(path.clone()), token.offset));
                    current = path;
                } else {
                    stack.push((None, token.offset));
                }
            }
            Tok::Close => {
                if let Some((Some(path), start)) = stack.pop() {
                    out.push(InlineModule {
                        start,
                        end: token.offset,
                        path: path.clone(),
                    });
                    current = path[..path.len() - 1].to_vec();
                }
            }
            _ => {}
        }
    }
    out
}

fn module_at(file_module: &[String], inline: &[InlineModule], offset: usize) -> Vec<String> {
    inline
        .iter()
        .filter(|module| module.start <= offset && offset <= module.end)
        .max_by_key(|module| module.start)
        .map(|module| module.path.clone())
        .unwrap_or_else(|| file_module.to_vec())
}

// ---------------------------------------------------------------------------------------------
// Use trees
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Leaf {
    path: Vec<String>,
    offset: usize,
    glob: bool,
    alias: Option<String>,
    public: bool,
}

#[derive(Clone, Debug)]
struct UseStmt {
    leaves: Vec<Leaf>,
}

fn visibility_before(tokens: &[Token], index: usize) -> bool {
    if index >= 1 && matches!(&tokens[index - 1].tok, Tok::Ident(name) if name == "pub") {
        return true;
    }
    index >= 4
        && matches!(&tokens[index - 4].tok, Tok::Ident(name) if name == "pub")
        && matches!(&tokens[index - 3].tok, Tok::Paren('('))
        && matches!(&tokens[index - 2].tok, Tok::Ident(name) if name == "crate")
        && matches!(&tokens[index - 1].tok, Tok::Paren(')'))
}

fn parse_alias(tokens: &[Token], pos: &mut usize) -> Option<String> {
    let is_as = matches!(tokens.get(*pos).map(|t| &t.tok), Some(Tok::Ident(name)) if name == "as");
    if !is_as {
        return None;
    }
    *pos += 1;
    match tokens.get(*pos).map(|t| &t.tok) {
        Some(Tok::Ident(alias)) => {
            *pos += 1;
            Some(alias.clone())
        }
        _ => None,
    }
}

fn parse_group(tokens: &[Token], pos: &mut usize, prefix: &[String], out: &mut Vec<Leaf>) {
    *pos += 1; // the opening brace
    loop {
        match tokens.get(*pos).map(|t| &t.tok) {
            Some(Tok::Close) => {
                *pos += 1;
                break;
            }
            Some(Tok::Comma) => {
                *pos += 1;
                continue;
            }
            None => break,
            _ => {}
        }
        let before = *pos;
        parse_tree(tokens, pos, prefix, out);
        if *pos == before {
            *pos += 1;
        }
    }
}

fn parse_tree(tokens: &[Token], pos: &mut usize, prefix: &[String], out: &mut Vec<Leaf>) {
    let Some(token) = tokens.get(*pos) else {
        return;
    };
    match &token.tok {
        Tok::Star => {
            out.push(Leaf {
                path: prefix.to_vec(),
                offset: token.offset,
                glob: true,
                alias: None,
                public: false,
            });
            *pos += 1;
            return;
        }
        Tok::Open => {
            parse_group(tokens, pos, prefix, out);
            return;
        }
        Tok::Ident(name) if name == "self" => {
            let offset = token.offset;
            *pos += 1;
            let alias = parse_alias(tokens, pos).or_else(|| prefix.last().cloned());
            out.push(Leaf {
                path: prefix.to_vec(),
                offset,
                glob: false,
                alias,
                public: false,
            });
            return;
        }
        Tok::Ident(_) => {}
        _ => {
            *pos += 1;
            return;
        }
    }

    let mut path = prefix.to_vec();
    let offset = token.offset;
    while let Some(Tok::Ident(segment)) = tokens.get(*pos).map(|t| &t.tok) {
        path.push(segment.clone());
        *pos += 1;
        match tokens.get(*pos).map(|t| &t.tok) {
            Some(Tok::PathSep) => {
                *pos += 1;
                match tokens.get(*pos).map(|t| &t.tok) {
                    Some(Tok::Open) => {
                        parse_group(tokens, pos, &path, out);
                        return;
                    }
                    Some(Tok::Star) => {
                        out.push(Leaf {
                            path: path.clone(),
                            offset,
                            glob: true,
                            alias: None,
                            public: false,
                        });
                        *pos += 1;
                        return;
                    }
                    _ => continue,
                }
            }
            _ => break,
        }
    }
    let alias = parse_alias(tokens, pos);
    out.push(Leaf {
        path,
        offset,
        glob: false,
        alias,
        public: false,
    });
}

fn parse_uses(tokens: &[Token]) -> (Vec<UseStmt>, Vec<(usize, usize)>) {
    let mut uses = Vec::new();
    let mut ranges = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if !matches!(&tokens[index].tok, Tok::Ident(name) if name == "use") {
            index += 1;
            continue;
        }
        let start = tokens[index].offset;
        let mut depth = 0usize;
        let mut end_index = index + 1;
        while end_index < tokens.len() {
            match &tokens[end_index].tok {
                Tok::Open => depth += 1,
                Tok::Close => depth = depth.saturating_sub(1),
                Tok::Semi if depth == 0 => break,
                _ => {}
            }
            end_index += 1;
        }
        if end_index >= tokens.len() {
            break;
        }
        let public = visibility_before(tokens, index);
        let mut leaves = Vec::new();
        let mut pos = index + 1;
        parse_tree(&tokens[..end_index], &mut pos, &[], &mut leaves);
        for leaf in &mut leaves {
            leaf.public = public;
        }
        uses.push(UseStmt { leaves });
        ranges.push((start, tokens[end_index].offset));
        index = end_index + 1;
    }
    (uses, ranges)
}

// ---------------------------------------------------------------------------------------------
// Path resolution
// ---------------------------------------------------------------------------------------------

/// Turn a `use` path into absolute segments from the crate root, or `None` for an external
/// path. Plain paths resolve from the current module, as Rust does for a child module or a
/// sibling declared in the same file.
fn absolute_for_use(
    module: &[String],
    path: &[String],
    modules: &HashSet<Vec<String>>,
) -> Option<Vec<String>> {
    let first = path.first()?.as_str();
    match first {
        "crate" => Some(path[1..].to_vec()),
        "self" => {
            let mut out = module.to_vec();
            out.extend_from_slice(&path[1..]);
            Some(out)
        }
        "super" => {
            let mut base = module.to_vec();
            let mut index = 0;
            while path.get(index).is_some_and(|segment| segment == "super") {
                base.pop()?;
                index += 1;
            }
            base.extend_from_slice(&path[index..]);
            Some(base)
        }
        _ => {
            let mut child = module.to_vec();
            child.push(first.to_owned());
            if modules.contains(&child) {
                let mut out = module.to_vec();
                out.extend_from_slice(path);
                Some(out)
            } else {
                None
            }
        }
    }
}

fn resolve_module(
    absolute: &[String],
    modules: &HashSet<Vec<String>>,
    reexports: &HashMap<(Vec<String>, String), Vec<String>>,
    depth: usize,
) -> Option<Vec<String>> {
    if depth > 32 {
        return None;
    }
    let mut current: Vec<String> = Vec::new();
    let mut index = 0;
    while index < absolute.len() {
        let segment = &absolute[index];
        let mut child = current.clone();
        child.push(segment.clone());
        if modules.contains(&child) {
            current = child;
            index += 1;
            continue;
        }
        if let Some(target) = reexports.get(&(current.clone(), segment.clone())) {
            let mut next = target.clone();
            next.extend_from_slice(&absolute[index + 1..]);
            return resolve_module(&next, modules, reexports, depth + 1);
        }
        if current.is_empty() {
            return None;
        }
        return Some(current);
    }
    Some(current)
}

// ---------------------------------------------------------------------------------------------
// Source collection and scanning
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct ParsedFile {
    rel: String,
    module: Vec<String>,
    source: String,
    stripped: String,
    inline: Vec<InlineModule>,
    uses: Vec<UseStmt>,
    use_ranges: Vec<(usize, usize)>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Violation {
    file: String,
    line: usize,
    path: String,
    rule: String,
}

fn collect_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_owned()];
    while let Some(directory) = stack.pop() {
        for entry in fs::read_dir(&directory).expect("read the src tree") {
            let entry = entry.expect("read a src entry");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                out.push(path);
            }
        }
    }
    assert!(
        !out.is_empty(),
        "no Rust sources under {}; the layer check would pass by accident",
        root.display()
    );
    out.sort();
    out
}

fn line_of(source: &str, offset: usize) -> usize {
    1 + source[..offset.min(source.len())]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count()
}

fn in_service(rel: &str) -> bool {
    rel.split('/').any(|part| part == "service")
}

fn format_path(path: &[String], glob: bool) -> String {
    let mut out = path.join("::");
    if glob {
        out.push_str("::*");
    }
    out
}

fn bare_paths(stripped: &str, ranges: &[(usize, usize)]) -> Vec<(usize, String)> {
    let bytes = stripped.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(end) = ranges
            .iter()
            .find(|(start, end)| *start <= i && i < *end)
            .map(|(_, end)| *end)
        {
            i = end;
            continue;
        }
        if !is_ident_start(bytes[i]) || (i > 0 && is_ident_byte(bytes[i - 1])) {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && is_ident_byte(bytes[i]) {
            i += 1;
        }
        let word = &stripped[start..i];
        if word != "crate" && word != "super" {
            continue;
        }
        if bytes.get(i) != Some(&b':') || bytes.get(i + 1) != Some(&b':') {
            continue;
        }
        i += 2;
        if word == "crate" {
            // one `crate::` prefix
        } else {
            loop {
                let mut next = i;
                while next < bytes.len() && is_ident_byte(bytes[next]) {
                    next += 1;
                }
                if &stripped[i..next] != "super"
                    || bytes.get(next) != Some(&b':')
                    || bytes.get(next + 1) != Some(&b':')
                {
                    break;
                }
                i = next + 2;
            }
        }
        let mut end = i;
        loop {
            let mut next = end;
            while next < bytes.len() && is_ident_byte(bytes[next]) {
                next += 1;
            }
            if next == end {
                break;
            }
            end = next;
            if bytes.get(end) != Some(&b':') || bytes.get(end + 1) != Some(&b':') {
                break;
            }
            end += 2;
        }
        if end > i {
            out.push((start, stripped[start..end].to_owned()));
            i = end;
        }
    }
    out
}

fn bare_absolute(module: &[String], path: &str) -> Option<Vec<String>> {
    let segments: Vec<&str> = path.split("::").collect();
    let first = *segments.first()?;
    if first == "crate" {
        return Some(segments[1..].iter().map(|s| (*s).to_owned()).collect());
    }
    if first != "super" {
        return None;
    }
    let mut base = module.to_vec();
    let mut index = 0;
    while segments.get(index) == Some(&"super") {
        base.pop()?;
        index += 1;
    }
    base.extend(segments[index..].iter().map(|s| (*s).to_owned()));
    Some(base)
}

fn scan(root: &Path) -> Vec<Violation> {
    let files = collect_files(root);
    let mut modules: HashSet<Vec<String>> = HashSet::new();
    modules.insert(Vec::new());
    let mut parsed = Vec::new();

    for path in files {
        let rel = path
            .strip_prefix(root)
            .expect("a path under src")
            .to_string_lossy()
            .replace('\\', "/");
        let module = module_of_rel(&rel);
        modules.insert(module.clone());
        let source = fs::read_to_string(&path).expect("read a source file");
        let stripped = strip(&source);
        let tokens = tokenize(&stripped);
        let inline = inline_modules(&tokens, &module);
        for inline_module in &inline {
            modules.insert(inline_module.path.clone());
        }
        let (uses, use_ranges) = parse_uses(&tokens);
        parsed.push(ParsedFile {
            rel,
            module,
            source,
            stripped,
            inline,
            uses,
            use_ranges,
        });
    }

    let mut reexports: HashMap<(Vec<String>, String), Vec<String>> = HashMap::new();
    for file in &parsed {
        for statement in &file.uses {
            for leaf in &statement.leaves {
                if leaf.glob || !leaf.public {
                    continue;
                }
                let module = module_at(&file.module, &file.inline, leaf.offset);
                let Some(absolute) = absolute_for_use(&module, &leaf.path, &modules) else {
                    continue;
                };
                let Some(alias) = leaf.alias.clone().or_else(|| leaf.path.last().cloned()) else {
                    continue;
                };
                reexports.insert((module, alias), absolute);
            }
        }
    }

    let mut violations = Vec::new();
    for file in &parsed {
        for statement in &file.uses {
            for leaf in &statement.leaves {
                let module = module_at(&file.module, &file.inline, leaf.offset);
                let path = format_path(&leaf.path, leaf.glob);
                let Some(layer) = layer_of(&module) else {
                    continue;
                };

                if leaf.glob {
                    let Some(absolute) = absolute_for_use(&module, &leaf.path, &modules) else {
                        if leaf.path.first().is_some_and(|segment| segment == "rune")
                            && in_service(&file.rel)
                        {
                            violations.push(Violation {
                                file: format!("src/{}", file.rel),
                                line: line_of(&file.source, leaf.offset),
                                path,
                                rule: "service/ may not import rune".to_owned(),
                            });
                        }
                        continue;
                    };
                    let Some(target) =
                        resolve_module(&absolute, &modules, &reexports, 0)
                    else {
                        continue;
                    };
                    if !target.is_empty()
                        && layer_of(&target).is_some_and(|target_layer| target_layer < layer)
                    {
                        violations.push(Violation {
                            file: format!("src/{}", file.rel),
                            line: line_of(&file.source, leaf.offset),
                            path: path.clone(),
                            rule: format!(
                                "{} may not import {}",
                                label_of(&module),
                                label_of(&target)
                            ),
                        });
                    }
                    for ((owner, alias), absolute) in &reexports {
                        if owner != &target {
                            continue;
                        }
                        let Some(imported) =
                            resolve_module(absolute, &modules, &reexports, 0)
                        else {
                            continue;
                        };
                        if layer_of(&imported).is_some_and(|target_layer| target_layer < layer) {
                            violations.push(Violation {
                                file: format!("src/{}", file.rel),
                                line: line_of(&file.source, leaf.offset),
                                path: format!("{path} -> {alias}"),
                                rule: format!(
                                    "{} may not import {}",
                                    label_of(&module),
                                    label_of(&imported)
                                ),
                            });
                        }
                    }
                    continue;
                }

                let Some(absolute) = absolute_for_use(&module, &leaf.path, &modules) else {
                    if leaf.path.first().is_some_and(|segment| segment == "rune")
                        && in_service(&file.rel)
                    {
                        violations.push(Violation {
                            file: format!("src/{}", file.rel),
                            line: line_of(&file.source, leaf.offset),
                            path,
                            rule: "service/ may not import rune".to_owned(),
                        });
                    }
                    continue;
                };
                let Some(target) = resolve_module(&absolute, &modules, &reexports, 0) else {
                    violations.push(Violation {
                        file: format!("src/{}", file.rel),
                        line: line_of(&file.source, leaf.offset),
                        path,
                        rule: "unresolved path".to_owned(),
                    });
                    continue;
                };
                if layer_of(&target).is_some_and(|target_layer| target_layer < layer) {
                    violations.push(Violation {
                        file: format!("src/{}", file.rel),
                        line: line_of(&file.source, leaf.offset),
                        path,
                        rule: format!(
                            "{} may not import {}",
                            label_of(&module),
                            label_of(&target)
                        ),
                    });
                }
            }
        }

        for (offset, path) in bare_paths(&file.stripped, &file.use_ranges) {
            let module = module_at(&file.module, &file.inline, offset);
            let Some(layer) = layer_of(&module) else {
                continue;
            };
            let Some(absolute) = bare_absolute(&module, &path) else {
                continue;
            };
            let Some(target) = resolve_module(&absolute, &modules, &reexports, 0) else {
                violations.push(Violation {
                    file: format!("src/{}", file.rel),
                    line: line_of(&file.source, offset),
                    path,
                    rule: "unresolved path".to_owned(),
                });
                continue;
            };
            if layer_of(&target).is_some_and(|target_layer| target_layer < layer) {
                violations.push(Violation {
                    file: format!("src/{}", file.rel),
                    line: line_of(&file.source, offset),
                    path,
                    rule: format!(
                        "{} may not import {}",
                        label_of(&module),
                        label_of(&target)
                    ),
                });
            }
        }
    }

    violations.sort_by(|left, right| {
        (&left.file, left.line, &left.path).cmp(&(&right.file, right.line, &right.path))
    });
    violations
}

// ---------------------------------------------------------------------------------------------
// The real tree and its exceptions
// ---------------------------------------------------------------------------------------------

struct Exception {
    file: &'static str,
    path: &'static str,
    count: usize,
    why: &'static str,
    resolves: &'static str,
}

/// Every cross-layer import that exists today. Each entry names the file, the exact path text
/// and how many times it appears; the list can only shrink. The comment says why it is there and
/// what removes it.
const EXCEPTIONS: &[Exception] = &[
    // The provider threads publish straight into the overlays they own. Moving them to a channel
    // the bar drains would drop the `rune` and `bar` dependencies together.
    Exception {
        file: "src/modules/audio/provider.rs",
        path: "crate::Bar",
        count: 1,
        why: "the audio provider pushes its snapshot into the bars it was started with",
        resolves: "publish audio messages on the provider channel and let the bar apply them",
    },
    Exception {
        file: "src/modules/battery.rs",
        path: "crate::Bar",
        count: 1,
        why: "the battery reader updates every bar overlay directly",
        resolves: "send battery readings down the provider channel",
    },
    Exception {
        file: "src/modules/network/provider.rs",
        path: "crate::Bar",
        count: 3,
        why: "the network provider owns the bar and panel overlays it refreshes",
        resolves: "publish network messages and let the bar and panel apply them",
    },
    // The usage sampler is the same shape, and it also names `rune` to hold the handles.
    Exception {
        file: "src/modules/usage/service/provider.rs",
        path: "rune::OverlayHandle",
        count: 1,
        why: "the CPU/RAM sampler holds overlay handles to publish a reading",
        resolves: "return readings on the provider channel instead of holding handles",
    },
    Exception {
        file: "src/modules/usage/service/provider.rs",
        path: "crate::Bar",
        count: 1,
        why: "the sampler calls `update_if` on every bar it holds",
        resolves: "the same channel move that removes the `rune` import",
    },
    // The wheel measures itself from the bar's surface height. This is one of the five blockers
    // in the generic-wheel debt listed in docs/architecture.md.
    Exception {
        file: "src/modules/usage/view/wheel/mod.rs",
        path: "crate::SURFACE",
        count: 1,
        why: "the wheel derives its height from the bar's surface",
        resolves: "pass the height in, or move the shared layout constant below the bar",
    },
    Exception {
        file: "src/modules/usage/view/wheel/tests.rs",
        path: "crate::SURFACE",
        count: 1,
        why: "the wheel test asserts its height equals the bar surface",
        resolves: "follow the same move as the constant above",
    },
];

fn check_with(root: &Path, exceptions: &[Exception]) -> Result<(), Vec<String>> {
    let violations = scan(root);
    let mut groups: HashMap<(&str, &str), Vec<&Violation>> = HashMap::new();
    for violation in &violations {
        groups
            .entry((violation.file.as_str(), violation.path.as_str()))
            .or_default()
            .push(violation);
    }

    let mut errors = Vec::new();
    for exception in exceptions {
        let found = groups
            .get(&(exception.file, exception.path))
            .map_or(0, Vec::len);
        if found == 0 {
            errors.push(format!(
                "stale exception: {}:{} no longer appears ({}); {}",
                exception.file, exception.path, exception.why, exception.resolves
            ));
            continue;
        }
        if found != exception.count {
            errors.push(format!(
                "exception count changed: {}:{} expected {}, found {}; {}",
                exception.file, exception.path, exception.count, found, exception.resolves
            ));
        }
    }

    for ((file, path), found) in &groups {
        let covered = exceptions
            .iter()
            .any(|exception| exception.file == *file && exception.path == *path);
        if covered {
            continue;
        }
        for violation in found {
            errors.push(format!(
                "{}:{}: {}: {}",
                violation.file, violation.line, violation.rule, violation.path
            ));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        errors.sort();
        Err(errors)
    }
}

fn check(root: &Path) -> Result<(), Vec<String>> {
    check_with(root, EXCEPTIONS)
}

#[test]
fn the_layers_hold() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    if let Err(errors) = check(&root) {
        panic!(
            "architecture violations:\n{}",
            errors.join("\n")
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The scanner tests itself on small trees
// ---------------------------------------------------------------------------------------------

fn fixture(name: &str, files: &[(&str, &str)]) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "omn-bar-architecture-{}-{}-{name}",
        std::process::id(),
        id
    ));
    fs::remove_dir_all(&root).unwrap_or(());
    for (rel, contents) in files {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create the fixture tree");
        }
        fs::write(path, contents).expect("write a fixture file");
    }
    root
}

#[test]
fn detects_a_cross_layer_import() {
    let root = fixture(
        "ui-bar",
        &[
            ("main.rs", "mod bar;\nmod ui;\n"),
            ("bar/mod.rs", "pub(crate) struct Bar;\n"),
            ("ui/mod.rs", "use crate::bar::Bar;\n"),
        ],
    );
    let violations = scan(&root);
    assert!(
        violations.iter().any(|violation| {
            violation.file == "src/ui/mod.rs"
                && violation.path == "crate::bar::Bar"
                && violation.rule == "ui may not import bar"
        }),
        "{violations:#?}"
    );
}

#[test]
fn detects_a_grouped_use_and_a_clean_sibling() {
    let root = fixture(
        "grouped",
        &[
            ("main.rs", "mod bar;\nmod theme;\nmod ui;\n"),
            ("bar/mod.rs", "pub(crate) struct Bar;\n"),
            ("theme/mod.rs", "pub(crate) struct Palette;\n"),
            (
                "ui/mod.rs",
                "use crate::{bar::Bar, theme::Palette};\n",
            ),
        ],
    );
    let violations = scan(&root);
    assert_eq!(
        violations.len(),
        1,
        "only the bar path should cross: {violations:#?}"
    );
    assert_eq!(violations[0].path, "crate::bar::Bar");
    assert_eq!(violations[0].rule, "ui may not import bar");
    assert_eq!(violations[0].line, 1, "the report names the source line");
}

#[test]
fn detects_a_cross_layer_path_outside_use() {
    let root = fixture(
        "bare-path",
        &[
            ("main.rs", "mod bar;\nmod ui;\n"),
            ("bar/mod.rs", "pub(crate) struct Bar;\n"),
            (
                "ui/mod.rs",
                "pub(crate) fn bar() -> crate::bar::Bar {\n    crate::bar::Bar\n}\n",
            ),
        ],
    );
    let violations = scan(&root);
    assert_eq!(
        violations.len(),
        2,
        "both the signature and the body cross: {violations:#?}"
    );
    assert!(violations.iter().any(|violation| violation.line == 1));
    assert!(violations.iter().any(|violation| violation.line == 2));
    assert!(
        violations
            .iter()
            .all(|violation| violation.rule == "ui may not import bar")
    );
}

#[test]
fn detects_a_violation_inside_a_cfg_test_module() {
    let root = fixture(
        "cfg-test",
        &[
            ("main.rs", "mod bar;\nmod theme;\n"),
            ("bar/mod.rs", "pub(crate) struct Bar;\n"),
            (
                "theme/mod.rs",
                "pub(crate) struct Palette;\n\n#[cfg(test)]\nmod tests {\n    use crate::bar::Bar;\n}\n",
            ),
        ],
    );
    let violations = scan(&root);
    assert!(
        violations.iter().any(|violation| {
            violation.file == "src/theme/mod.rs"
                && violation.line == 5
                && violation.rule == "theme may not import bar"
        }),
        "{violations:#?}"
    );
}

#[test]
fn follows_a_module_facade_reexport() {
    let root = fixture(
        "facade",
        &[
            ("main.rs", "mod modules;\nmod theme;\n"),
            ("theme/mod.rs", "use crate::modules::usage::wheel::Wheel;\n"),
            ("modules/mod.rs", "pub mod usage;\n"),
            ("modules/usage.rs", "pub mod view;\npub(crate) use view::wheel;\n"),
            ("modules/usage/view/mod.rs", "pub mod wheel;\n"),
            (
                "modules/usage/view/wheel/mod.rs",
                "pub(crate) struct Wheel;\n",
            ),
        ],
    );
    let violations = scan(&root);
    assert!(
        violations.iter().any(|violation| {
            violation.file == "src/theme/mod.rs"
                && violation.path == "crate::modules::usage::wheel::Wheel"
                && violation.rule == "theme may not import modules"
        }),
        "the facade must resolve to the modules layer: {violations:#?}"
    );
}

#[test]
fn an_unused_exception_is_reported_stale() {
    let root = fixture(
        "stale",
        &[
            ("main.rs", "mod theme;\n"),
            ("theme/mod.rs", "pub(crate) struct Palette;\n"),
        ],
    );
    let exceptions = [Exception {
        file: "src/theme/mod.rs",
        path: "crate::bar::Bar",
        count: 1,
        why: "test",
        resolves: "test",
    }];
    let errors = check_with(&root, &exceptions).expect_err("the exception is not used");
    assert!(
        errors.iter().any(|error| error.starts_with("stale exception:")),
        "{errors:#?}"
    );
}

#[test]
fn follows_a_root_reexport() {
    let root = fixture(
        "reexport",
        &[
            (
                "main.rs",
                "mod bar;\nmod theme;\npub(crate) use bar::Bar;\n",
            ),
            ("bar/mod.rs", "pub(crate) struct Bar;\n"),
            ("theme/mod.rs", "use crate::Bar;\n"),
        ],
    );
    let violations = scan(&root);
    assert!(
        violations.iter().any(|violation| {
            violation.file == "src/theme/mod.rs"
                && violation.path == "crate::Bar"
                && violation.rule == "theme may not import bar"
        }),
        "{violations:#?}"
    );
}

#[test]
fn detects_rune_in_a_service_directory() {
    let root = fixture(
        "service",
        &[
            ("main.rs", "mod modules;\n"),
            ("modules/mod.rs", "pub mod network;\n"),
            ("modules/network/mod.rs", "pub mod service;\n"),
            (
                "modules/network/service/mod.rs",
                "use rune::OverlayHandle;\n",
            ),
        ],
    );
    let violations = scan(&root);
    assert!(
        violations.iter().any(|violation| {
            violation.file == "src/modules/network/service/mod.rs"
                && violation.path == "rune::OverlayHandle"
                && violation.rule == "service/ may not import rune"
        }),
        "{violations:#?}"
    );
}

#[test]
fn resolves_a_cross_layer_glob() {
    let root = fixture(
        "glob",
        &[
            (
                "main.rs",
                "mod bar;\nmod theme;\npub(crate) use bar::Bar;\n",
            ),
            ("bar/mod.rs", "pub(crate) struct Bar;\n"),
            ("theme/mod.rs", "use super::*;\n"),
        ],
    );
    let violations = scan(&root);
    assert!(
        violations.iter().any(|violation| {
            violation.file == "src/theme/mod.rs"
                && violation.rule == "theme may not import bar"
        }),
        "{violations:#?}"
    );
}

#[test]
fn a_clean_tree_has_no_violations() {
    let root = fixture(
        "clean",
        &[
            (
                "main.rs",
                "mod bar;\nmod modules;\nmod theme;\nmod ui;\n",
            ),
            ("bar/mod.rs", "use crate::modules::State;\nuse crate::theme::Palette;\n"),
            ("modules/mod.rs", "pub(crate) struct State;\nuse crate::ui::Button;\n"),
            ("ui/mod.rs", "pub(crate) struct Button;\nuse crate::theme::Palette;\n"),
            ("theme/mod.rs", "pub(crate) struct Palette;\nuse crate::i18n;\n"),
            ("i18n.rs", "use crate::theme::Palette;\n"),
        ],
    );
    let violations = scan(&root);
    assert!(violations.is_empty(), "{violations:#?}");
}

#[test]
#[should_panic(expected = "no Rust sources")]
fn an_empty_tree_fails_loudly() {
    // A wrong `CARGO_MANIFEST_DIR` must not turn the layer check into a no-op.
    let root = fixture("empty", &[("README.md", "no sources here\n")]);
    let _ = scan(&root);
}

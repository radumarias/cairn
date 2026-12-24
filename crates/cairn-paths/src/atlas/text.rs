//! Names and sentences, as the map and the lessons show them.

/// The longest sentence, in characters. A longer one is cut at a word.
const MAX_SENTENCE: usize = 220;

/// How many characters of a paragraph are read for its first sentence. The rest
/// is for the addresses of its links.
const MAX_PARAGRAPH: usize = 4000;

/// The longest signature, in characters.
const MAX_SIGNATURE: usize = 240;

/// How many characters of a file are searched for its opening comment.
const HEAD: usize = 1500;

/// The name in a label of graphify's: `.route()` is `route`, and `Router<S>`
/// is `Router`. A label that is not a name, such as the text of a comment, is
/// kept.
pub(crate) fn bare_name(label: &str) -> &str {
    let name = label.strip_suffix("()").unwrap_or(label);
    let name = name.strip_prefix('.').unwrap_or(name);
    match name.split_once('<') {
        Some((bare, _)) if name.ends_with('>') && !bare.is_empty() => bare,
        _ => name,
    }
}

/// The first sentence of a comment, on one line. `code` stays in backticks, a
/// link keeps only its text, and a tag such as `@param` ends it. A heading
/// counts when there is no text below it. `None` when there is no text.
pub(super) fn sentence(doc: &str) -> Option<String> {
    first_sentence(doc, is_tag)
}

/// [`sentence`] of a text that is no comment, so that no line of it is a tag.
pub(crate) fn sentence_of_text(text: &str) -> Option<String> {
    first_sentence(text, |_| false)
}

/// What is behind `。`, `！` or `？` when it ends no sentence.
const NAMED: &str = "`\"'」』）”’)。！？,，、";

fn first_sentence(doc: &str, is_tag: impl Fn(&str) -> bool) -> Option<String> {
    let mut lines = doc.lines().map(str::trim).peekable();
    let mut title = None;
    while let Some(line) = lines.next_if(|l| l.is_empty() || is_markup(l) || heading(l).is_some()) {
        // One of a single word, such as `# Panics`, says nothing.
        title = title.or(heading(line).filter(|t| !is_one_word(t)));
    }
    let next = lines.peek().copied().unwrap_or("```");
    if is_code(next) || (title.is_some() && (is_no_text(next) || is_tag(next))) {
        return title.map(|t| cut(&without_links(start_of(t, MAX_PARAGRAPH)), MAX_SENTENCE));
    }
    let first = lines.next().unwrap_or_default();
    let paragraph = std::iter::once(first.strip_prefix("> ").unwrap_or(first))
        .chain(lines)
        .take_while(|l| !l.is_empty() && !is_tag(l))
        .collect::<Vec<_>>()
        .join(" ");
    let text = without_links(start_of(
        &paragraph.split_whitespace().collect::<Vec<_>>().join(" "),
        MAX_PARAGRAPH,
    ));
    let mut end = text.len();
    // A sentence is at least twenty characters long, so that `e.g. x` or a
    // one-word heading does not end it. Chinese and Japanese say as much in five,
    // and have no blank behind it. A mark that is only named is in quotes or in a row.
    for (n, (i, c)) in text.char_indices().enumerate() {
        let next = text[i + c.len_utf8()..].chars().next();
        let ends = match c {
            '.' | '!' | '?' => n >= 20 && next.is_none_or(char::is_whitespace),
            '。' | '！' | '？' => n >= 5 && !next.is_some_and(|c| NAMED.contains(c)),
            _ => false,
        };
        if ends {
            end = i + c.len_utf8();
            break;
        }
    }
    let text = text[..end].trim();
    (!text.is_empty()).then(|| cut(text, MAX_SENTENCE))
}

/// The first `max` characters of `text`.
fn start_of(text: &str, max: usize) -> &str {
    &text[..text.char_indices().nth(max).map_or(text.len(), |(i, _)| i)]
}

/// `text` in at most `max` characters, cut after a word and marked with `…`.
pub(super) fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let head: String = text.chars().take(max - 1).collect();
    let head = head.rsplit_once(' ').map_or(head.as_str(), |(h, _)| h);
    format!("{}…", head.trim_end())
}

/// The text of a Markdown heading.
fn heading(line: &str) -> Option<&str> {
    let text = line.trim_start_matches('#');
    let marks = line.len() - text.len();
    ((1..=6).contains(&marks) && text.starts_with(' ')).then(|| text.trim())
}

/// Whether `text` is a single word. Chinese, Japanese and Thai have no blanks
/// between theirs, so nobody can tell.
fn is_one_word(text: &str) -> bool {
    let without_blanks = |c: char| {
        matches!(
            c,
            '\u{e00}'..='\u{e7f}'
                | '\u{3040}'..='\u{30ff}'
                | '\u{3400}'..='\u{9fff}'
                | '\u{f900}'..='\u{faff}'
                | '\u{20000}'..='\u{3ffff}'
        )
    };
    !text.contains(char::is_whitespace) && !text.contains(without_blanks)
}

/// Whether a line of a comment begins with a tag such as `@param`.
/// `@scope/name` is a package.
fn is_tag(line: &str) -> bool {
    line.strip_prefix('@').is_some_and(|tag| {
        let word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
        !tag.trim_start_matches(word).starts_with('/')
    })
}

/// Whether a line begins a block of code.
fn is_code(line: &str) -> bool {
    line.starts_with("```") || line.starts_with("~~~")
}

/// Whether a line begins a list or a table, or stands out (`*See also ...*`): the
/// heading above it says more.
fn is_no_text(line: &str) -> bool {
    let numbered = line.trim_start_matches(|c: char| c.is_ascii_digit());
    line.starts_with(['-', '*', '+', '|', '!'])
        || (numbered.len() < line.len() && numbered.starts_with(['.', ')']))
}

/// Whether a line is nothing but a tag of HTML, such as `<div class="warning">`.
fn is_markup(line: &str) -> bool {
    line.strip_prefix('<')
        .and_then(|l| l.strip_suffix('>'))
        .is_some_and(|l| !l.contains(['<', '>']) && !l.contains("://"))
}

/// `[text](url)`, `[text][name]` and `` [`Name`] `` as `text` and `` `Name` ``.
/// What is in backticks is code, and `` `grid[y][x]` `` has no link in it.
/// Neither has `grid[y][x]` without them.
fn without_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find(['[', '`']) {
        if rest[open..].starts_with('`') {
            let code = rest[open + 1..]
                .find('`')
                .map_or(rest.len(), |n| open + n + 2);
            out.push_str(&rest[..code]);
            rest = &rest[code..];
            continue;
        }
        out.push_str(&rest[..open]);
        let before = rest[..open].chars().next_back();
        let is_index =
            before.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ')' | ']'));
        let tail = &rest[open + 1..];
        let Some(close) = tail.find(']') else {
            rest = &rest[open..];
            break;
        };
        let (inner, after) = (&tail[..close], &tail[close + 1..]);
        let target = |open: char, close: char| {
            let (_, rest) = after.strip_prefix(open)?.split_once(close)?;
            Some(rest)
        };
        let named = || target('[', ']').filter(|_| !is_index);
        match target('(', ')').or_else(named) {
            Some(r) if !inner.is_empty() => {
                out.push_str(inner);
                rest = r;
            }
            _ if inner.len() > 2 && inner.starts_with('`') && inner.ends_with('`') => {
                out.push_str(inner);
                rest = after;
            }
            _ => {
                out.push('[');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A declaration on one line, without the spaces a formatter leaves when it
/// spreads the parameters over several.
pub(super) fn signature(text: &str) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    cut(&one.replace("( ", "(").replace(", )", ")"), MAX_SIGNATURE)
}

/// How many comments that do not say what a file is are passed over.
const MOST_NOTICES: usize = 3;

/// One sentence that says what a file is, from the comment it opens with, or
/// from the first paragraph of a Markdown page. A notice about the licence is
/// passed over, and the comment behind it counts.
pub(super) fn opening(path: &str, text: &str) -> Option<String> {
    let ext = path
        .rsplit('/')
        .next()?
        .rsplit_once('.')
        .map_or("", |(_, e)| e)
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "md" | "mdx" | "markdown") {
        return markdown(text);
    }
    let head = start_of(text, HEAD);
    let mut body = head.trim_start_matches('\u{feff}').trim_start();
    if body.starts_with("<script")
        && let Some((_, rest)) = body.split_once('>')
    {
        body = rest.trim_start();
    }
    let hash = !matches!(ext.as_str(), "json" | "cfg" | "rs" | "ts" | "svelte");
    if body.starts_with("#!") && hash {
        body = body.split_once('\n')?.1;
    }
    for _ in 0..=MOST_NOTICES {
        let (lines, rest) = comment(body, &ext, hash)?;
        let mut said = lines.iter().map(String::as_str).peekable();
        while said.next_if(|l| l.is_empty() || is_for_a_tool(l)).is_some() {}
        let said = said.collect::<Vec<_>>().join("\n");
        let said = without_file_tag(&said);
        // One word is a heading for what comes next: `// Std`.
        if !is_one_word(said) && !is_notice(said) {
            return sentence(said);
        }
        body = rest.trim_start();
    }
    None
}

/// Whether a comment says nothing about the file: it begins with the licence, or
/// with a tag such as `@import` or `@typedef`.
fn is_notice(said: &str) -> bool {
    const NOTICES: [&str; 10] = [
        "copyright",
        "(c) ",
        "\u{a9}",
        "spdx-",
        "licensed ",
        "license:",
        "all rights reserved",
        "this file is part of",
        "this source code is licensed",
        "use of this source code",
    ];
    let said = said.to_lowercase();
    is_tag(&said) || NOTICES.iter().any(|n| said.starts_with(n))
}

/// `text` without the tag that says that it is about the whole file. The tag can
/// have a line of its own.
fn without_file_tag(text: &str) -> &str {
    let tags = ["@fileoverview", "@overview", "@file"];
    let rest = tags.iter().find_map(|t| text.strip_prefix(t));
    let rest = rest.filter(|r| r.is_empty() || r.starts_with(char::is_whitespace));
    rest.map_or(text, str::trim_start)
}

/// Whether a line of a comment is for a tool and not for a person: `@ts-check`,
/// `-*- coding: utf-8 -*-`.
fn is_for_a_tool(line: &str) -> bool {
    let marks = ["@ts-", "-*-", "eslint-", "<reference "];
    marks.iter().any(|m| line.starts_with(m))
}

/// The lines of the comment that `body` begins with, and what is behind it.
fn comment<'a>(body: &'a str, ext: &str, hash: bool) -> Option<(Vec<String>, &'a str)> {
    let block = |open: &str, close: &str| {
        let (inner, rest) = body.strip_prefix(open)?.split_once(close)?;
        let lines = inner
            .lines()
            .map(|l| l.trim().trim_start_matches(['*', '!']).trim().to_owned());
        Some((lines.collect(), rest))
    };
    let lines = |mark: &str, not: &[char]| {
        let (mut said, mut rest) = (Vec::new(), body);
        // `//!` below `// Copyright` is a comment of its own.
        let docs = |text: &str| text.starts_with(['/', '!']);
        let first = docs(body.strip_prefix(mark)?);
        while let Some(text) = rest
            .lines()
            .next()
            .and_then(|l| l.trim().strip_prefix(mark))
            && !text.starts_with(not)
            && docs(text) == first
        {
            said.push(text.trim_start_matches(['/', '!']).trim().to_owned());
            rest = rest.split_once('\n').map_or("", |(_, r)| r);
        }
        (!said.is_empty()).then_some((said, rest))
    };
    match body {
        b if b.starts_with("/*") => block("/*", "*/"),
        b if b.starts_with("//") => lines("//", &[]),
        b if b.starts_with("<!--") => block("<!--", "-->"),
        b if b.starts_with("(*") => block("(*", "*)"),
        b if b.starts_with("/-") => block("/-", "-/"),
        b if b.starts_with("\"\"\"") => block("\"\"\"", "\"\"\""),
        b if b.starts_with("--") && matches!(ext, "sql" | "lua" | "hs") => lines("--", &[]),
        b if b.starts_with('#') && hash => lines("#", &['[', '!']),
        _ => None,
    }
}

fn markdown(text: &str) -> Option<String> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let body = match text.strip_prefix("---\n") {
        Some(rest) => rest.split_once("\n---\n").map_or(rest, |(_, b)| b),
        None => &text,
    };
    let start = body.lines().position(|l| {
        !l.trim().is_empty()
            && !l
                .trim_start()
                .starts_with(['#', '>', '!', '[', '<', '|', '-', '*'])
    })?;
    let lines: Vec<&str> = body.lines().skip(start).collect();
    // Such as `@version 1.4.0`. A tag further down is a word of the text.
    if is_tag(lines[0].trim_start()) {
        return None;
    }
    sentence_of_text(&lines.join("\n").replace("**", "").replace("__", ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_what_graphify_adds() {
        for (label, name) in [
            (".route()", "route"),
            ("Router<S>", "Router"),
            ("main()", "main"),
            (".gitignore", "gitignore"),
            ("impl<T> Store", "impl<T> Store"),
        ] {
            assert_eq!(bare_name(label), name);
        }
    }

    #[test]
    fn a_sentence_ends_at_its_end_and_keeps_code() {
        assert_eq!(
            sentence("Reads a [`Node`] and\nits [text](https://x.y). Then more.\n\nLater.")
                .as_deref(),
            Some("Reads a `Node` and its text.")
        );
        assert_eq!(
            sentence("Cairn. It teaches a codebase.").as_deref(),
            Some("Cairn. It teaches a codebase.")
        );
        assert_eq!(sentence("\n \n"), None);
        assert_eq!(
            sentence("An [`Arg`][crate::Arg] of a [group][g] in `grid[y][x]`").as_deref(),
            Some("An `Arg` of a group in `grid[y][x]`")
        );
        for (doc, said) in [
            ("# Panics\nWhen it is empty.", Some("When it is empty.")),
            ("# The store\n\nKeeps notes.", Some("Keeps notes.")),
            ("## One more way\n\n```\nrun()\n```", Some("One more way")),
            (
                "# The most asked\n\n1. How?\n2. Why?",
                Some("The most asked"),
            ),
            ("# Examples", None),
            ("# Example\n\n```\nrun()\n```", None),
            ("A version\n> 3 is new.", Some("A version > 3 is new.")),
            ("#256: it waits.", Some("#256: it waits.")),
            (
                "<div class=\"warning\">\n\nNot for paths.\n\n</div>",
                Some("Not for paths."),
            ),
            ("> A tool for notes.", Some("A tool for notes.")),
            ("# The store\n@module store", Some("The store")),
            ("# 配置说明", Some("配置说明")),
            ("读取[配置][c]的文件", Some("读取配置的文件")),
            ("解析配置文件。返回结果。", Some("解析配置文件。")),
            (
                "Splits a text at \"。\" and '！'.",
                Some("Splits a text at \"。\" and '！'."),
            ),
            (
                "The ends of a sentence: 。！？, and a dot.",
                Some("The ends of a sentence: 。！？, and a dot."),
            ),
            (
                "Gives `？` on some systems.",
                Some("Gives `？` on some systems."),
            ),
            // These languages have blanks between their words.
            ("# Übersicht\n\n```\nrun()\n```", None),
            ("# Описание\n\n1. Как?", Some("1. Как?")),
            (
                "Used by\n@acme/widgets and others.",
                Some("Used by @acme/widgets and others."),
            ),
            (
                "Reads grid[y][x] of a [group][g].",
                Some("Reads grid[y][x] of a group."),
            ),
        ] {
            assert_eq!(sentence(doc).as_deref(), said, "{doc}");
        }
        assert_eq!(
            sentence("Moves the map\n@param to the place").as_deref(),
            Some("Moves the map")
        );
        assert_eq!(sentence("@param to the place\n@returns the map"), None);
        assert_eq!(
            sentence("An array [1, 2] stays.").as_deref(),
            Some("An array [1, 2] stays.")
        );
        let long = sentence(&"word ".repeat(100)).expect("a sentence");
        assert!(long.chars().count() <= MAX_SENTENCE && long.ends_with("word…"));
    }

    /// Each `[` looks for its end, so a long row of them must not be read whole.
    #[test]
    fn a_paragraph_is_read_only_so_far() {
        let row = format!("An odd page {}", "[é".repeat(1_000_000));
        for text in [format!("# {row}"), row] {
            let said = sentence(&text).expect("a sentence");
            assert!(said.starts_with("An odd page"));
            assert!(said.chars().count() <= MAX_SENTENCE);
        }
        assert_eq!(start_of("éa", 1), "é");
        assert_eq!(start_of("éa", 9), "éa");
    }

    #[test]
    fn a_file_says_what_it_is_in_its_opening_comment() {
        for (path, text, want) in [
            (
                "a.rs",
                "//! Reads the graph.\n//! And more here.\n\nuse x;\n",
                "Reads the graph. And more here.",
            ),
            (
                "a.ts",
                "/**\n * Draws the map of a codebase.\n * @module\n */\n",
                "Draws the map of a codebase.",
            ),
            (
                "A.svelte",
                "<script lang=\"ts\">\n  // One row of the list of files.\n  let x;",
                "One row of the list of files.",
            ),
            (
                "run.sh",
                "#!/bin/sh\n# Runs the checks of the project.\nset -e\n",
                "Runs the checks of the project.",
            ),
            (
                "a.py",
                "\"\"\"Loads the plans of a team.\"\"\"\nimport os\n",
                "Loads the plans of a team.",
            ),
            (
                "README.md",
                "# Title\n\n> note\n\nA **tiny** key-value service.\n",
                "A tiny key-value service.",
            ),
        ] {
            assert_eq!(opening(path, text).as_deref(), Some(want), "{path}");
        }
        assert_eq!(opening("a.rs", "#![allow(x)]\nfn main() {}"), None);
        assert_eq!(opening("a.json", "{}"), None);
        assert_eq!(opening("empty.py", ""), None);
        assert_eq!(opening("bang.sh", "#!/bin/sh"), None);
    }

    #[test]
    fn a_notice_about_the_licence_does_not_say_what_a_file_is() {
        for (path, text, want) in [
            (
                "a.go",
                "// Copyright 2024 The Authors.\n//\n// Licensed under the Apache License.\n\n\
                 // Package a reads the graph of a repository.\npackage a\n",
                Some("Package a reads the graph of a repository."),
            ),
            ("a.rs", "// Std\nuse std::fmt;\n", None),
            (
                "a.rs",
                "// SPDX-License-Identifier: MIT\n//! Reads the graph of a repository.\n",
                Some("Reads the graph of a repository."),
            ),
            (
                "a.java",
                "/*\n * Copyright (c) 2024.\n *\n * All rights reserved.\n */\npackage a;\n",
                None,
            ),
            (
                "a.py",
                "# -*- coding: utf-8 -*-\n# Loads the plans of a team.\nimport os\n",
                Some("Loads the plans of a team."),
            ),
            (
                "a.js",
                "/** @import { A } from './b' */\n/* Draws the map of a codebase. */\n",
                Some("Draws the map of a codebase."),
            ),
            ("b.js", "// @ts-check\n", None),
            (
                "b.ts",
                "/** @fileoverview Draws the map of a codebase. */\n",
                Some("Draws the map of a codebase."),
            ),
            (
                "c.js",
                "// @ts-check\n// Draws the map of a codebase\n// @param a the map\n",
                Some("Draws the map of a codebase"),
            ),
            (
                "d.js",
                "/**\n * @fileoverview\n * Draws the map of a codebase.\n */\n",
                Some("Draws the map of a codebase."),
            ),
            // What is behind the tag can be a tag or a notice too.
            (
                "d.js",
                "/**\n * @fileoverview\n * @author Ann\n */\n// Draws the map of a codebase\n",
                Some("Draws the map of a codebase"),
            ),
            (
                "d.c",
                "/**\n * @file\n * Copyright 2020 Ann\n */\n// Draws the map of a codebase\n",
                Some("Draws the map of a codebase"),
            ),
            (
                "d.go",
                "// ────────────\n\n// Draws the map of a codebase\n",
                Some("Draws the map of a codebase"),
            ),
            // These words have no blanks between them.
            (
                "d.go",
                "// 解析配置文件并返回结果\npackage d\n",
                Some("解析配置文件并返回结果"),
            ),
            (
                "README.md",
                "# Widgets\n\n@acme/widgets draws buttons,\n@media rules and more.\n",
                Some("@acme/widgets draws buttons, @media rules and more."),
            ),
            (
                "README.md",
                "@version 1.4.0\n@date 2015-10-26\n\nWidgets\n=======\n",
                None,
            ),
        ] {
            assert_eq!(opening(path, text).as_deref(), want, "{path}");
        }
    }

    #[test]
    fn a_signature_fits_on_one_line() {
        assert_eq!(
            signature("fn a(\n    x: u8,\n    y: u8,\n) -> u8"),
            "fn a(x: u8, y: u8) -> u8"
        );
    }
}

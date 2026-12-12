//! The text of one plan file, read into a [`PlanFile`].
//!
//! The file is parsed by `toml` into a table that keeps the span of every key
//! and value, and the plan is read from that table by hand: each key against
//! the keys the format knows, each value against its type. Every error is a
//! [`Reason`] that Cairn words itself, with the line of the key or value at
//! fault. The `toml` crate's own message is never passed on, as it can quote
//! the file.

use std::collections::HashSet;
use std::fmt;
use std::ops::Range;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::{
    FORMAT, MAX_ENTRIES, MAX_HASH_CHARS, MAX_NOTE_CHARS, MAX_TARGET_CHARS, MAX_TITLE_CHARS,
    is_valid_name,
};

/// One plan file, read and checked against the format. Nothing in it is
/// resolved against the graph yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFile {
    /// The plan's name in the list and the player.
    pub title: String,
    /// The entries, in reading order.
    pub entries: Vec<Entry>,
}

/// One `[[step]]` of a plan file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A whole generated path, in place.
    Include(IncludeEntry),
    /// A step of the lead's own.
    Own(OwnStep),
}

impl Entry {
    /// The line of the plan file the entry starts on, from 1.
    pub fn line(&self) -> u32 {
        match self {
            Self::Include(i) => i.line,
            Self::Own(o) => o.line,
        }
    }
}

/// A generator a plan can include.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Include {
    /// `orientation`.
    Orientation,
    /// `core-abstractions`.
    CoreAbstractions,
    /// `follow-request`.
    FollowRequest,
    /// `area-deep-dive`, with a file that picks the area.
    AreaDeepDive,
}

impl Include {
    /// Every generator a plan can include, in the order of the format.
    pub const ALL: [Self; 4] = [
        Self::Orientation,
        Self::CoreAbstractions,
        Self::FollowRequest,
        Self::AreaDeepDive,
    ];

    /// The name a plan file gives it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Orientation => "orientation",
            Self::CoreAbstractions => "core-abstractions",
            Self::FollowRequest => "follow-request",
            Self::AreaDeepDive => "area-deep-dive",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.as_str() == name)
    }
}

impl fmt::Display for Include {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `include = "..."`, with the `file` of an Area deep dive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncludeEntry {
    /// The line of the plan file the entry starts on.
    pub line: u32,
    /// The generator.
    pub include: Include,
    /// The repository of a system the path is named after, from
    /// `include = "<repo>/<generator>"`. `None` for a bare generator name.
    pub repo: Option<String>,
    /// For [`Include::AreaDeepDive`], the file that picks the area, as
    /// written. `None` for every other generator.
    pub file: Option<Text>,
}

/// A step of the lead's own: a file or a symbol with a note, or a note alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnStep {
    /// The line of the plan file the entry starts on.
    pub line: u32,
    /// The step's name inside the plan; it follows [`is_valid_name`].
    pub id: String,
    /// The heading, when the file gives one.
    pub title: Option<String>,
    /// The file the step shows, as written.
    pub file: Option<Text>,
    /// A symbol inside `file`, as written. Only with `file`.
    pub symbol: Option<Text>,
    /// The lead's words.
    pub note: Option<String>,
    /// The step's hash when the note was last confirmed.
    pub content_hash: Option<String>,
}

/// A string of a plan file with the line it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    /// The text, as written.
    pub text: String,
    /// The line it is on, from 1.
    pub line: u32,
}

/// Why a plan file is not a plan. Every reason is worded by Cairn and holds
/// no text from the file, so a message can be shown as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// `.cairn` or `.cairn/plans` is a symbolic link.
    LinkedDir,
    /// `.cairn` or `.cairn/plans` is not a directory.
    NotADir,
    /// `.cairn` or `.cairn/plans` could not be read.
    DirUnreadable,
    /// `.cairn/plans` holds more than [`MAX_DIR_ENTRIES`](super::MAX_DIR_ENTRIES)
    /// entries.
    DirTooLarge,
    /// More than [`MAX_PLAN_FILES`](super::MAX_PLAN_FILES) plan files; this
    /// many were not read.
    TooManyFiles(usize),
    /// The file name breaks the rule for a plan's name.
    BadName,
    /// The plan file is a symbolic link, or not a regular file.
    NotAFile,
    /// The plan file is larger than [`MAX_PLAN_BYTES`](super::MAX_PLAN_BYTES).
    TooLarge,
    /// The plan file could not be read.
    FileUnreadable,
    /// The plan file is not UTF-8.
    NotUtf8,
    /// The file is not valid TOML.
    NotToml,
    /// A key the format does not know.
    UnknownKey,
    /// A known key with a value of another type.
    WrongType {
        /// The key.
        key: &'static str,
        /// What its value must be, as a noun with its article.
        want: &'static str,
    },
    /// A required key is missing.
    Missing(&'static str),
    /// A string that must not be empty is.
    Empty(&'static str),
    /// A string longer than its limit.
    TooLong(&'static str),
    /// `format` is larger than this build reads.
    NewerFormat,
    /// `format` is not a version that exists.
    BadFormat,
    /// More than [`MAX_ENTRIES`] entries.
    TooManyEntries,
    /// An entry with both `include` and `id`.
    IncludeAndId,
    /// An entry with neither `include` nor `id`.
    NoIncludeNorId,
    /// `include` names no generator.
    UnknownInclude,
    /// A key of an own step in an `include` entry.
    NotWithInclude(&'static str),
    /// `include = "area-deep-dive"` with no `file`.
    DeepDiveNeedsFile,
    /// `file` with an `include` other than `area-deep-dive`.
    FileOnlyForDeepDive,
    /// An `id` that breaks the rule.
    BadId,
    /// An `id` used by an earlier entry.
    DuplicateId,
    /// `symbol` with no `file`.
    SymbolWithoutFile,
    /// An own step with neither `file` nor `note`.
    NoFileNorNote,
    /// An own step with no `file` and no `title`.
    NoTitle,
    /// `content_hash` on a step with no `note`.
    HashWithoutNote,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use super::{MAX_DIR_ENTRIES, MAX_NAME_CHARS, MAX_PLAN_BYTES, MAX_PLAN_FILES};
        match self {
            Self::LinkedDir => f.write_str(
                "`.cairn` or `.cairn/plans` is a symbolic link; no plan is read through a link",
            ),
            Self::NotADir => f.write_str("`.cairn` or `.cairn/plans` is not a directory"),
            Self::DirUnreadable => f.write_str("`.cairn` or `.cairn/plans` could not be read"),
            Self::DirTooLarge => write!(
                f,
                "`.cairn/plans` holds more than {MAX_DIR_ENTRIES} entries; no plan in it is read"
            ),
            Self::TooManyFiles(n) => {
                let s = if *n == 1 { " was" } else { "s were" };
                write!(
                    f,
                    "{n} plan file{s} not read: at most {MAX_PLAN_FILES} are read, the first by name"
                )
            }
            Self::BadName => write!(
                f,
                "a plan's file name is its name and `.toml`; the name is lower-case letters, \
                 digits and `-`, starts with a letter or a digit and is at most \
                 {MAX_NAME_CHARS} characters"
            ),
            Self::NotAFile => f.write_str(
                "the plan file is a symbolic link or not a regular file, and is not read",
            ),
            Self::TooLarge => write!(
                f,
                "the plan file is larger than {} KiB, and is not read",
                MAX_PLAN_BYTES / 1024
            ),
            Self::FileUnreadable => f.write_str("the plan file could not be read"),
            Self::NotUtf8 => f.write_str("the plan file is not UTF-8 text"),
            Self::NotToml => f.write_str("not valid TOML"),
            Self::UnknownKey => f.write_str("unknown key"),
            Self::WrongType { key, want } => write!(f, "`{key}` must be {want}"),
            Self::Missing(key) => write!(f, "`{key}` is missing"),
            Self::Empty(key) => write!(f, "`{key}` is empty"),
            Self::TooLong(key) => {
                let limit = match *key {
                    "title" => MAX_TITLE_CHARS,
                    "note" => MAX_NOTE_CHARS,
                    "content_hash" => MAX_HASH_CHARS,
                    _ => MAX_TARGET_CHARS,
                };
                write!(f, "`{key}` is longer than {limit} characters")
            }
            Self::NewerFormat => f.write_str(
                "the plan is written in a newer format than this Cairn reads; a newer Cairn is needed",
            ),
            Self::BadFormat => write!(f, "`format` must be {FORMAT}"),
            Self::TooManyEntries => write!(f, "a plan has at most {MAX_ENTRIES} steps"),
            Self::IncludeAndId => f.write_str("a step has either `include` or `id`, not both"),
            Self::NoIncludeNorId => f.write_str("a step needs `include` or `id`"),
            Self::UnknownInclude => f.write_str(
                "`include` must be `orientation`, `core-abstractions`, `follow-request` \
                 or `area-deep-dive`, in a system with `<repository>/` before it",
            ),
            Self::NotWithInclude(key) => write!(f, "`{key}` does not go with `include`"),
            Self::DeepDiveNeedsFile => {
                f.write_str("`include = \"area-deep-dive\"` needs the `file` that picks the area")
            }
            Self::FileOnlyForDeepDive => {
                f.write_str("`file` goes with `include` only for `area-deep-dive`")
            }
            Self::BadId => write!(
                f,
                "`id` must be lower-case letters, digits and `-`, start with a letter or a digit \
                 and be at most {MAX_NAME_CHARS} characters"
            ),
            Self::DuplicateId => f.write_str("`id` is used twice"),
            Self::SymbolWithoutFile => f.write_str("`symbol` needs `file`"),
            Self::NoFileNorNote => f.write_str("a step needs `file` or `note`"),
            Self::NoTitle => f.write_str("a step with no `file` needs a `title`"),
            Self::HashWithoutNote => {
                f.write_str("`content_hash` pins a note, and the step has no `note`")
            }
        }
    }
}

/// Why a plan file is not a plan, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("{}{reason}", at_line(*line))]
pub struct PlanError {
    /// The line of the plan file, from 1, when the error is at one.
    pub line: Option<u32>,
    /// The reason.
    pub reason: Reason,
}

fn at_line(line: Option<u32>) -> String {
    line.map(|l| format!("line {l}: ")).unwrap_or_default()
}

impl PlanError {
    pub(super) fn whole(reason: Reason) -> Self {
        Self { line: None, reason }
    }
}

/// Reads the text of a plan file. The first error found is returned: `format`
/// first, as a newer format may have keys this build does not know, then in
/// the order of the file; what an entry is (`include` or `id`) is checked
/// before its other keys.
pub fn parse(text: &str) -> Result<PlanFile, PlanError> {
    let lines = Lines::new(text);
    let doc = DeTable::parse(text).map_err(|e| PlanError {
        line: Some(e.span().map_or(1, |s| lines.at(s.start))),
        reason: Reason::NotToml,
    })?;
    Reader { lines: &lines }.plan(doc.get_ref())
}

/// Byte offsets to line numbers.
struct Lines {
    starts: Vec<usize>,
}

impl Lines {
    fn new(text: &str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { starts }
    }

    /// The line, from 1, that holds the byte at `offset`.
    fn at(&self, offset: usize) -> u32 {
        let line = self.starts.partition_point(|&s| s <= offset).max(1);
        u32::try_from(line).unwrap_or(u32::MAX)
    }
}

type Table<'i> = DeTable<'i>;
type Value<'i> = Spanned<DeValue<'i>>;

/// A key of a table, `None` when the format does not know it, its span and
/// its value.
type Field<'t, 'i> = (Option<&'static str>, Range<usize>, &'t Value<'i>);

const TOP_KEYS: [&str; 3] = ["format", "title", "step"];
const ENTRY_KEYS: [&str; 7] = [
    "include",
    "id",
    "title",
    "file",
    "symbol",
    "note",
    "content_hash",
];

struct Reader<'l> {
    lines: &'l Lines,
}

impl Reader<'_> {
    fn err(&self, span: Range<usize>, reason: Reason) -> PlanError {
        PlanError {
            line: Some(self.lines.at(span.start)),
            reason,
        }
    }

    fn line(&self, span: Range<usize>) -> u32 {
        self.lines.at(span.start)
    }

    /// The entries of a table in the order of the file, each key as one of
    /// `keys` or `None`.
    fn fields<'t, 'i>(&self, table: &'t Table<'i>, keys: &[&'static str]) -> Vec<Field<'t, 'i>> {
        let mut entries: Vec<Field<'t, 'i>> = table
            .iter()
            .map(|(k, v)| {
                let known = keys.iter().copied().find(|known| *known == k.get_ref());
                (known, k.span(), v)
            })
            .collect();
        entries.sort_by_key(|(_, at, _)| at.start);
        entries
    }

    fn string(&self, key: &'static str, v: &Value<'_>) -> Result<String, PlanError> {
        match v.get_ref() {
            DeValue::String(s) if s.is_empty() => Err(self.err(v.span(), Reason::Empty(key))),
            DeValue::String(s) => Ok(s.to_string()),
            _ => Err(self.err(
                v.span(),
                Reason::WrongType {
                    key,
                    want: "a string",
                },
            )),
        }
    }

    /// A string of at most `limit` characters.
    fn bounded(&self, key: &'static str, v: &Value<'_>, limit: usize) -> Result<String, PlanError> {
        let s = self.string(key, v)?;
        if s.chars().count() > limit {
            return Err(self.err(v.span(), Reason::TooLong(key)));
        }
        Ok(s)
    }

    fn text(&self, key: &'static str, v: &Value<'_>) -> Result<Text, PlanError> {
        Ok(Text {
            text: self.bounded(key, v, MAX_TARGET_CHARS)?,
            line: self.line(v.span()),
        })
    }

    fn plan(&self, doc: &Table<'_>) -> Result<PlanFile, PlanError> {
        // `format` first: a newer format may have keys this build does not know.
        let mut format_seen = false;
        if let Some(v) = doc.get("format") {
            format_seen = true;
            let n = match v.get_ref() {
                DeValue::Integer(i) => i64::from_str_radix(i.as_str(), i.radix()).ok(),
                _ => {
                    return Err(self.err(
                        v.span(),
                        Reason::WrongType {
                            key: "format",
                            want: "a whole number",
                        },
                    ));
                }
            };
            match n {
                Some(n) if n == FORMAT => {}
                Some(n) if n > FORMAT => return Err(self.err(v.span(), Reason::NewerFormat)),
                // Too large for an `i64`: newer still, or far below 1.
                None if v
                    .get_ref()
                    .as_integer()
                    .is_some_and(|i| i.as_str().starts_with('-')) =>
                {
                    return Err(self.err(v.span(), Reason::BadFormat));
                }
                None => return Err(self.err(v.span(), Reason::NewerFormat)),
                Some(_) => return Err(self.err(v.span(), Reason::BadFormat)),
            }
        }
        let mut title = None;
        let mut entries = Vec::new();
        for (key, at, v) in self.fields(doc, &TOP_KEYS) {
            match key {
                None => return Err(self.err(at, Reason::UnknownKey)),
                Some(key @ "title") => title = Some(self.bounded(key, v, MAX_TITLE_CHARS)?),
                Some("step") => entries = self.entries(v)?,
                Some(_) => {}
            }
        }
        if !format_seen {
            return Err(PlanError {
                line: Some(1),
                reason: Reason::Missing("format"),
            });
        }
        let Some(title) = title else {
            return Err(PlanError {
                line: Some(1),
                reason: Reason::Missing("title"),
            });
        };
        Ok(PlanFile { title, entries })
    }

    fn entries(&self, v: &Value<'_>) -> Result<Vec<Entry>, PlanError> {
        let not_a_list = || {
            self.err(
                v.span(),
                Reason::WrongType {
                    key: "step",
                    want: "a list of tables, written `[[step]]`",
                },
            )
        };
        let DeValue::Array(items) = v.get_ref() else {
            return Err(not_a_list());
        };
        let mut ids: HashSet<String> = HashSet::new();
        let mut out = Vec::with_capacity(items.len().min(MAX_ENTRIES));
        for (i, item) in items.iter().enumerate() {
            let DeValue::Table(table) = item.get_ref() else {
                return Err(not_a_list());
            };
            if i == MAX_ENTRIES {
                return Err(self.err(item.span(), Reason::TooManyEntries));
            }
            let entry = self.entry(table, item.span())?;
            if let Entry::Own(own) = &entry
                && !ids.insert(own.id.clone())
            {
                let at = table.get("id").map_or(item.span(), Spanned::span);
                return Err(self.err(at, Reason::DuplicateId));
            }
            out.push(entry);
        }
        Ok(out)
    }

    fn entry(&self, table: &Table<'_>, span: Range<usize>) -> Result<Entry, PlanError> {
        let fields = self.fields(table, &ENTRY_KEYS);
        // The line of the entry's `[[step]]`, or of its `{` when inline.
        let line = self.line(span);
        let get = |key: &str| {
            fields
                .iter()
                .find(|(k, ..)| *k == Some(key))
                .map(|(_, _, v)| *v)
        };
        match (get("include"), get("id")) {
            (Some(_), Some(id)) => Err(self.err(id.span(), Reason::IncludeAndId)),
            (None, None) => Err(PlanError {
                line: Some(line),
                reason: Reason::NoIncludeNorId,
            }),
            (Some(include), None) => self.include(&fields, include, line),
            (None, Some(_)) => self.own(&fields, line),
        }
    }

    fn include(
        &self,
        fields: &[Field<'_, '_>],
        include: &Value<'_>,
        line: u32,
    ) -> Result<Entry, PlanError> {
        let name = self.string("include", include)?;
        let (repo, generator_name) = match name.split_once('/') {
            Some((repo, rest)) => (Some(repo), rest),
            None => (None, name.as_str()),
        };
        let generator = Include::from_name(generator_name)
            .filter(|_| repo.is_none_or(cairn_graph::engine::is_member_name));
        let Some(generator) = generator else {
            return Err(self.err(include.span(), Reason::UnknownInclude));
        };
        let repo = repo.map(str::to_owned);
        let mut file = None;
        for (key, at, v) in fields {
            match *key {
                None => return Err(self.err(at.clone(), Reason::UnknownKey)),
                Some("include") => {}
                Some(key @ "file") if generator == Include::AreaDeepDive => {
                    file = Some(self.text(key, v)?);
                }
                Some("file") => return Err(self.err(at.clone(), Reason::FileOnlyForDeepDive)),
                Some(other) => return Err(self.err(at.clone(), Reason::NotWithInclude(other))),
            }
        }
        if generator == Include::AreaDeepDive && file.is_none() {
            return Err(PlanError {
                line: Some(line),
                reason: Reason::DeepDiveNeedsFile,
            });
        }
        Ok(Entry::Include(IncludeEntry {
            line,
            include: generator,
            repo,
            file,
        }))
    }

    fn own(&self, fields: &[Field<'_, '_>], line: u32) -> Result<Entry, PlanError> {
        let mut step = OwnStep {
            line,
            id: String::new(),
            title: None,
            file: None,
            symbol: None,
            note: None,
            content_hash: None,
        };
        let mut symbol_at = None;
        let mut hash_at = None;
        for (key, at, v) in fields {
            let Some(key) = *key else {
                return Err(self.err(at.clone(), Reason::UnknownKey));
            };
            match key {
                "id" => {
                    let id = self.string(key, v)?;
                    if !is_valid_name(&id) {
                        return Err(self.err(v.span(), Reason::BadId));
                    }
                    step.id = id;
                }
                "title" => step.title = Some(self.bounded(key, v, MAX_TITLE_CHARS)?),
                "file" => step.file = Some(self.text(key, v)?),
                "symbol" => {
                    step.symbol = Some(self.text(key, v)?);
                    symbol_at = Some(at.clone());
                }
                "note" => step.note = Some(self.bounded(key, v, MAX_NOTE_CHARS)?),
                "content_hash" => {
                    step.content_hash = Some(self.bounded(key, v, MAX_HASH_CHARS)?);
                    hash_at = Some(at.clone());
                }
                _ => {}
            }
        }
        if let (Some(at), None) = (hash_at, &step.note) {
            return Err(self.err(at, Reason::HashWithoutNote));
        }
        let fail = |reason| PlanError {
            line: Some(line),
            reason,
        };
        if step.file.is_none() {
            if let Some(at) = symbol_at {
                return Err(self.err(at, Reason::SymbolWithoutFile));
            }
            if step.note.is_none() {
                return Err(fail(Reason::NoFileNorNote));
            }
            if step.title.is_none() {
                return Err(fail(Reason::NoTitle));
            }
        }
        Ok(Entry::Own(step))
    }
}

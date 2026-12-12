//! `cairn plan`: start, check and pin onboarding plans
//! (`.cairn/plans/<name>.toml`, see `docs/design/teams.md`).
//!
//! Everything printed from a plan file or from the graph goes through
//! [`escape`] first: the repository may be a stranger's.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use cairn_core::{NodeId, Path as CorePath, PlanProblemKind};
use cairn_graph::engine::Engine;
use cairn_paths::generators::{
    CORE_ABSTRACTIONS_ID, Curriculum, ORIENTATION_ID, follow_request::FOLLOW_REQUEST_ID,
};
use cairn_paths::plans::{
    self, ComposedPlan, Composer, Entry, PLANS_DIR, PlanInput, Unpinnable, is_valid_name,
    read_plans,
};
use cairn_server::Snapshot;
use cairn_store::bundle::looks_private;
use toml_edit::{DocumentMut, Item, Value};

use super::build::load;

/// How many plans with problems the `bake` line names.
const BAKE_NAMES: usize = 3;

/// Escapes every character outside printable ASCII (and the backslash), so
/// text from a plan file or the graph cannot drive the terminal.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            _ => {
                let _ = write!(out, "{}", c.escape_unicode());
            }
        }
    }
    out
}

/// The plans of `repo`, read and composed over `snapshot` as `serve` serves
/// them.
pub fn compose(repo: &Path, snapshot: &Snapshot) -> (Vec<PlanInput>, Vec<ComposedPlan>) {
    let lookup = |id: &NodeId| snapshot.node(id);
    let curriculum = Curriculum::new(snapshot.graph(), snapshot.hierarchy(), snapshot.areas())
        .with_nodes(&lookup)
        .with_repo(snapshot.roots());
    let generated: Vec<CorePath> = curriculum.paths().into_iter().map(|g| g.path).collect();
    let inputs = read_plans(repo);
    let composed = Composer::new(&curriculum, &generated).compose_all(&inputs);
    (inputs, composed)
}

/// Whether the plan has a problem that makes `cairn plan check` fail.
fn has_error(plan: &ComposedPlan) -> bool {
    plan.path
        .problems
        .iter()
        .any(|p| p.kind != PlanProblemKind::NoteOutdated)
}

/// The text of a problem, as `cairn_paths::plans` words it, escaped.
fn problem_text(plan: &ComposedPlan, i: usize) -> String {
    // The message of an unreadable plan starts with its line already.
    let text = plan
        .diagnostics
        .get(i)
        .and_then(|d| d.reason)
        .map_or_else(|| plan.path.problems[i].message.clone(), |r| r.to_string());
    escape(&text)
}

/// One line per plan with a problem, for `cairn serve`'s start.
pub fn serve_lines(plans: &[ComposedPlan]) -> Vec<String> {
    plans
        .iter()
        .filter(|p| !p.path.problems.is_empty())
        .map(|p| {
            let n = p.path.problems.len();
            format!(
                "warning: plan {}: {n} problem{}: {} (run `cairn plan check`)",
                escape(&p.file),
                if n == 1 { "" } else { "s" },
                problem_text(p, 0)
            )
        })
        .collect()
}

/// The one line about the plans for `cairn bake`.
pub fn bake_line(plans: &[ComposedPlan]) -> String {
    if plans.is_empty() {
        return "plans: none".to_owned();
    }
    let bad: Vec<&ComposedPlan> = plans
        .iter()
        .filter(|p| !p.path.problems.is_empty())
        .collect();
    let mut line = format!("plans: {}, {} with problems", plans.len(), bad.len());
    if !bad.is_empty() {
        let names: Vec<String> = bad
            .iter()
            .take(BAKE_NAMES)
            .map(|p| escape(&p.file))
            .collect();
        let _ = write!(line, " ({}", names.join(", "));
        if bad.len() > BAKE_NAMES {
            let _ = write!(line, ", and {} more", bad.len() - BAKE_NAMES);
        }
        line.push(')');
        line.push_str("; run `cairn plan check`");
    }
    line
}

/// `.cairn` and `.cairn/plans` must be real directories or absent; a link is
/// never followed for writing.
fn check_writable_dirs(repo: &Path) -> Result<()> {
    for (rel, shown) in [(".cairn", ".cairn"), (".cairn/plans", PLANS_DIR)] {
        match fs::symlink_metadata(repo.join(rel)) {
            Ok(m) if m.file_type().is_symlink() => {
                bail!("{shown} is a symbolic link; refusing to write behind it")
            }
            Ok(m) if !m.is_dir() => bail!("{shown} is not a directory"),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e).with_context(|| format!("cannot look at {shown}")),
        }
    }
    Ok(())
}

fn check_name(name: &str) -> Result<()> {
    if is_valid_name(name) {
        Ok(())
    } else {
        bail!(
            "a plan's name is lower-case letters, digits and `-`, starts with a letter or a digit, \
             and has at most {} characters",
            plans::MAX_NAME_CHARS
        )
    }
}

/// `cairn plan new`.
pub fn new(engine: &Engine, repo: &Path, name: &str) -> Result<()> {
    check_name(name)?;
    let repo_root = repo
        .canonicalize()
        .map(cairn_agent::runner::without_verbatim)
        .with_context(|| format!("cannot open repository {}", repo.display()))?;
    check_writable_dirs(&repo_root)?;
    let prepared = load(engine, &repo_root)?.into_served()?;
    let snapshot = &prepared.snapshot;
    let lookup = |id: &NodeId| snapshot.node(id);
    let curriculum = Curriculum::new(snapshot.graph(), snapshot.hierarchy(), snapshot.areas())
        .with_nodes(&lookup)
        .with_repo(snapshot.roots());
    let generated: Vec<String> = curriculum
        .paths()
        .into_iter()
        .map(|g| g.path.id.to_string())
        .collect();
    let text = template(name, &generated);

    let dir = prepared.repo.join(PLANS_DIR);
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {PLANS_DIR}"))?;
    // The directories were just made or checked; look again in case one was
    // swapped for a link in between.
    check_writable_dirs(&prepared.repo)?;
    let file = dir.join(format!("{name}.toml"));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                anyhow::anyhow!("{PLANS_DIR}/{name}.toml exists; not overwriting it")
            } else {
                anyhow::Error::new(e).context(format!("cannot write {PLANS_DIR}/{name}.toml"))
            }
        })?;
    f.write_all(text.as_bytes())
        .with_context(|| format!("cannot write {PLANS_DIR}/{name}.toml"))?;
    println!("wrote {PLANS_DIR}/{name}.toml");
    println!("edit it, then run `cairn plan check`");
    Ok(())
}

/// The starting file: an `include` for each generated path that exists and a
/// commented example of every other kind of entry.
fn template(name: &str, generated: &[String]) -> String {
    let mut s = format!("format = 1\ntitle = \"{name}\"\n\n");
    // In a system a repository's path is `<repo>/<generator>`, which an
    // `include` names as it is.
    for generator in [ORIENTATION_ID, CORE_ABSTRACTIONS_ID, FOLLOW_REQUEST_ID] {
        // The system's Orientation tours every repository, so a repository's
        // own is left out.
        for id in generated.iter().filter(|g| {
            *g == generator
                || (generator != ORIENTATION_ID
                    && g.strip_suffix(generator).is_some_and(|r| r.ends_with('/')))
        }) {
            let _ = write!(s, "[[step]]\ninclude = \"{id}\"\n\n");
        }
    }
    s.push_str(
        "# More entries, in reading order. Remove the leading `# ` to use one.\n\
         \n\
         # A step with only a note.\n\
         # [[step]]\n\
         # id = \"welcome\"\n\
         # title = \"Welcome\"\n\
         # note = \"Start here.\"\n\
         \n\
         # A symbol in a file, with your note. `cairn plan pin` records the code it was written for.\n\
         # [[step]]\n\
         # id = \"the-store\"\n\
         # file = \"src/store.rs\"\n\
         # symbol = \"Store\"\n\
         # note = \"Everything that persists goes through this.\"\n\
         \n\
         # A whole file.\n\
         # [[step]]\n\
         # id = \"errors\"\n\
         # file = \"src/error.rs\"\n\
         \n\
         # The deep dive of the area that holds a file.\n\
         # [[step]]\n\
         # include = \"area-deep-dive\"\n\
         # file = \"src/service.rs\"\n",
    );
    s
}

/// `cairn plan check`. Prints the problems; an error when the exit code is 1.
pub fn check(engine: &Engine, repo: &Path, strict: bool) -> Result<()> {
    let prepared = load(engine, repo)?.into_served()?;
    let (inputs, composed) = compose(&prepared.repo, &prepared.snapshot);
    // This directory and, in a system, every member's.
    let dirs = prepared.analysed_dirs();
    let names_a_dir = |n: &str| dirs.iter().any(|d| looks_private(n, d.to_str()));
    let (mut errors, mut warnings, mut private) = (0usize, 0usize, 0usize);
    for (input, plan) in inputs.iter().zip(&composed) {
        let file = escape(&plan.file);
        for (i, problem) in plan.path.problems.iter().enumerate() {
            let at = plan.diagnostics.get(i).cloned().unwrap_or_default();
            let line = at.line.unwrap_or(1);
            let text = problem_text(plan, i);
            if problem.kind == PlanProblemKind::NoteOutdated {
                warnings += 1;
                println!("{file}:{line}: warning: {text}");
            } else {
                errors += 1;
                println!("{file}:{line}: {text}");
            }
            for e in &at.elsewhere {
                let mut s = format!("  suggestion: the same name is in {}", escape(&e.file));
                if let Some(sym) = &e.symbol {
                    let _ = write!(s, " as `{}`", escape(sym));
                }
                if let Some(l) = e.line {
                    let _ = write!(s, " (line {l})");
                }
                println!("{s}");
            }
        }
        for r in &plan.remarks {
            println!("{file}:{}: remark: {}", r.line, escape(&r.message));
        }
        if let Ok(parsed) = &input.plan {
            for entry in &parsed.entries {
                if let Entry::Own(own) = entry
                    && own.note.as_deref().is_some_and(names_a_dir)
                {
                    private += 1;
                    println!(
                        "{file}:{}: warning: the note holds an absolute path or an email address; it will be committed",
                        own.line
                    );
                }
            }
        }
    }
    let failed = composed.iter().filter(|p| has_error(p)).count();
    println!(
        "plans: {}, {errors} problem{}, {} warning{}",
        composed.len(),
        if errors == 1 { "" } else { "s" },
        warnings + private,
        if warnings + private == 1 { "" } else { "s" },
    );
    if failed > 0 || (strict && warnings > 0) {
        bail!("the plans have problems");
    }
    Ok(())
}

/// Which steps `cairn plan pin` is asked for.
#[derive(Debug, Clone, Default)]
pub struct PinArgs {
    /// The plan's name.
    pub plan: String,
    /// The step ids named; empty for the default form.
    pub steps: Vec<String>,
    /// `--all`.
    pub all: bool,
}

/// `cairn plan pin`.
pub fn pin(engine: &Engine, repo: &Path, args: &PinArgs) -> Result<()> {
    check_name(&args.plan)?;
    let repo_root = repo
        .canonicalize()
        .map(cairn_agent::runner::without_verbatim)
        .with_context(|| format!("cannot open repository {}", repo.display()))?;
    check_writable_dirs(&repo_root)?;
    let rel = format!("{PLANS_DIR}/{}.toml", args.plan);
    let path = repo_root.join(&rel);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_file() => {}
        Ok(_) => bail!("{rel} is not a regular file"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!("there is no plan {rel}"),
        Err(e) => return Err(e).with_context(|| format!("cannot look at {rel}")),
    }
    let prepared = load(engine, &repo_root)?.into_served()?;
    let snapshot = &prepared.snapshot;
    let lookup = |id: &NodeId| snapshot.node(id);
    let curriculum = Curriculum::new(snapshot.graph(), snapshot.hierarchy(), snapshot.areas())
        .with_nodes(&lookup)
        .with_repo(snapshot.roots());
    let generated: Vec<CorePath> = curriculum.paths().into_iter().map(|g| g.path).collect();
    let input = read_plans(&prepared.repo)
        .into_iter()
        .find(|i| i.name.as_deref() == Some(args.plan.as_str()))
        .with_context(|| format!("there is no plan {rel}"))?;
    let parsed = match &input.plan {
        Ok(p) => p,
        Err(e) => bail!("{rel} is unreadable: {}", escape(&e.to_string())),
    };
    let pins = Composer::new(&curriculum, &generated).pin(&args.plan, parsed);

    // Which steps this form is about.
    let mut chosen = Vec::new();
    if args.steps.is_empty() {
        for p in &pins {
            if args.all || p.pinned.is_none() {
                chosen.push(p);
            } else if p.is_outdated() {
                println!(
                    "outdated: step `{}` is pinned to code that has changed; read its note again, then run `cairn plan pin {} {}`",
                    escape(&p.id),
                    args.plan,
                    escape(&p.id)
                );
            }
        }
    } else {
        for id in &args.steps {
            match pins.iter().find(|p| &p.id == id) {
                Some(p) => chosen.push(p),
                None => bail!("{rel} has no step `{}` with a note", escape(id)),
            }
        }
    }

    let mut writes: Vec<(&str, &str)> = Vec::new();
    for p in &chosen {
        match &p.hash {
            Ok(h) => writes.push((p.id.as_str(), h.as_str())),
            Err(Unpinnable::TargetMissing) => println!(
                "skipped: step `{}` (line {}): its file or symbol was not found",
                escape(&p.id),
                p.line
            ),
            Err(Unpinnable::NoHash) => println!(
                "skipped: step `{}` (line {}): it has no code with a hash (a note alone, or code that is not enriched)",
                escape(&p.id),
                p.line
            ),
        }
    }
    if pins.is_empty() {
        println!("nothing to pin: the plan has no step with a note");
        return Ok(());
    }
    if writes.is_empty() {
        if pins.iter().all(|p| p.hash.is_err()) {
            println!("nothing can be pinned: no step with a note has a hash");
        } else {
            println!("nothing to pin");
        }
        return Ok(());
    }

    let text = fs::read_to_string(&path).with_context(|| format!("cannot read {rel}"))?;
    let updated = write_hashes(&text, &writes)?;
    // What is written must still be a plan, and the hashes the ones asked for.
    let reparsed = plans::parse(&updated)
        .map_err(|e| anyhow::anyhow!("pinning would break {rel}: {}", escape(&e.to_string())))?;
    for (id, hash) in &writes {
        let ok = reparsed.entries.iter().any(|e| {
            matches!(e, Entry::Own(o) if o.id == *id && o.content_hash.as_deref() == Some(*hash))
        });
        if !ok {
            bail!("pinning would not write the hash of step `{}`", escape(id));
        }
    }
    // A link may have appeared while the graph was loading.
    check_writable_dirs(&prepared.repo)?;
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_file() => m,
        _ => bail!("{rel} is not a regular file"),
    };
    // The file is replaced, which needs the directory's permission, not the
    // file's: refuse a plan its user could not have written, as `fs::write`
    // did, and one marked read-only.
    let denied = match fs::OpenOptions::new().write(true).open(&path) {
        Ok(_) => false,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => true,
        Err(e) => return Err(e).with_context(|| format!("cannot open {rel} for writing")),
    };
    if meta.permissions().readonly() || denied {
        bail!("{rel} is read-only; not pinning");
    }
    replace_file(&path, updated.as_bytes(), &meta).with_context(|| {
        format!(
            "cannot write {rel} (pin writes a new file in {PLANS_DIR} and renames it over the plan)"
        )
    })?;
    for (id, hash) in &writes {
        println!("pinned: step `{}` to {}", escape(id), escape(hash));
    }
    Ok(())
}

/// Replaces `path` with `bytes` so that a crash or a full disk never leaves a
/// half-written plan: the bytes go to a new file in the same directory, are
/// flushed, and that file is renamed over `path`. The rename replaces a link
/// at `path` rather than writing through it. `old` is the metadata of the
/// file it replaces: the new file gets its mode and, on Unix, its owner where
/// the user may set it. Access lists and extended attributes of the old file
/// are not carried over. It needs write access to the directory: a plan its
/// user may write in a directory they may not is refused, and a plan pinned
/// by someone other than its owner becomes theirs unless they are root.
fn replace_file(path: &Path, bytes: &[u8], old: &fs::Metadata) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    remove_leftovers(dir, &name);
    let (tmp, mut f) = new_beside(dir, &name)?;
    let written = (|| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, fchown};
            // Best effort: only root may give a file away, but a member of
            // the plan's group may still give it that group.
            if fchown(&f, Some(old.uid()), Some(old.gid())).is_err() {
                let _ = fchown(&f, None, Some(old.gid()));
            }
        }
        f.write_all(bytes)?;
        f.set_permissions(old.permissions())?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        // The rename itself is durable once the directory is flushed. Best
        // effort: not every platform opens a directory.
        if let Ok(d) = fs::File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    drop(f);
    if written.is_err() {
        // Only the file made above; the plan itself is untouched.
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// The prefix of the temporary files `pin` makes for the plan file `name`.
fn tmp_prefix(name: &str) -> String {
    format!(".{name}.pin-")
}

/// How old a temporary file must be before it counts as left behind, so a pin
/// running at the same time keeps its own.
const LEFTOVER_AGE: std::time::Duration = std::time::Duration::from_secs(600);

/// Removes the temporary files an interrupted pin of `name` left in `dir`:
/// regular files only, never a link, only names `new_beside` makes, and only
/// those older than [`LEFTOVER_AGE`].
fn remove_leftovers(dir: &Path, name: &str) {
    let prefix = tmp_prefix(name);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let file = e.file_name();
        let file = file.to_string_lossy();
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= LEFTOVER_AGE);
        if file.starts_with(&prefix)
            && file.ends_with(".tmp")
            && e.file_type().is_ok_and(|t| t.is_file())
            && old
        {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// A new, empty file in `dir` named after `name`, and its path. The name is
/// hidden, ends in `.tmp` (never `*.toml`, so a file a crash leaves behind is
/// never read as a plan) and differs from run to run, so such a leftover never
/// blocks a later pin. `create_new` never opens a file or a link that is
/// already there.
fn new_beside(dir: &Path, name: &str) -> std::io::Result<(std::path::PathBuf, fs::File)> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let mut last = None;
    for attempt in 0u32..16 {
        let tmp = dir.join(format!(
            "{}{}-{nanos:08x}-{attempt}.tmp",
            tmp_prefix(name),
            std::process::id()
        ));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        // Readable by its owner only until it gets the plan's own mode.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no free temporary name")))
}

/// Sets `content_hash` on the `[[step]]` entries with these ids, changing
/// nothing else in the text. A file written with CRLF line endings keeps them.
fn write_hashes(text: &str, writes: &[(&str, &str)]) -> Result<String> {
    let out = set_hashes(text, writes)?;
    // `toml_edit` writes the lines it formats itself with `\n` and keeps the
    // rest as they were, so a CRLF file would come back with mixed endings.
    // Only a file whose every line ends in CRLF is written back so; a file
    // with mixed endings is left as `toml_edit` writes it.
    let crlf = text.contains('\n') && text.matches('\n').count() == text.matches("\r\n").count();
    if crlf {
        Ok(out.replace("\r\n", "\n").replace('\n', "\r\n"))
    } else {
        Ok(out)
    }
}

fn set_hashes(text: &str, writes: &[(&str, &str)]) -> Result<String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|_| anyhow::anyhow!("the plan file cannot be edited"))?;
    let steps = doc
        .get_mut("step")
        .and_then(Item::as_array_of_tables_mut)
        .context("the plan file's steps are not written as `[[step]]` tables, which pin edits")?;
    for (id, hash) in writes {
        let table = steps
            .iter_mut()
            .find(|t| t.get("id").and_then(Item::as_str) == Some(id))
            .with_context(|| format!("step `{}` is not in the file", escape(id)))?;
        let mut value = Value::from(*hash);
        if let Some(old) = table.get("content_hash").and_then(Item::as_value) {
            // Keep the spacing and the comment after the old value.
            *value.decor_mut() = old.decor().clone();
        } else {
            // A fresh key goes after the last one, its value spaced as usual.
            value.decor_mut().set_prefix(" ");
        }
        table.insert("content_hash", Item::Value(value));
    }
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_leaves_printable_ascii_and_escapes_the_rest() {
        assert_eq!(escape("src/a b.rs"), "src/a b.rs");
        assert_eq!(
            escape("a\u{1b}[31m\n\u{202e}é"),
            "a\\u{1b}[31m\\u{a}\\u{202e}\\u{e9}"
        );
        assert_eq!(escape("a\\b"), "a\\\\b");
    }

    #[test]
    fn bake_line_counts_and_names_plans_with_problems() {
        assert_eq!(bake_line(&[]), "plans: none");
        assert!(serve_lines(&[]).is_empty());
    }

    #[test]
    fn write_hashes_adds_and_replaces_in_place() {
        let text = "title = \"t\"\n\n# c\n[[step]]\nid = \"a\" # x\nnote = \"n\"\n\n[[step]]\nid = \"b\"\nnote = \"n\"\ncontent_hash = \"old\" # keep\n";
        let out = write_hashes(text, &[("a", "h1"), ("b", "h2")]).unwrap();
        assert_eq!(
            out,
            "title = \"t\"\n\n# c\n[[step]]\nid = \"a\" # x\nnote = \"n\"\ncontent_hash = \"h1\"\n\n[[step]]\nid = \"b\"\nnote = \"n\"\ncontent_hash = \"h2\" # keep\n"
        );
    }

    #[test]
    fn write_hashes_keeps_crlf_line_endings() {
        let lf = "format = 1\ntitle = \"t\"\n\n# c\n[[step]]\nid = \"a\" # x\ntitle = \"A\"\nnote = \"\"\"\none\ntwo\n\"\"\"\n";
        let crlf = lf.replace('\n', "\r\n");
        let out = write_hashes(&crlf, &[("a", "h1")]).unwrap();
        assert_eq!(
            out,
            write_hashes(lf, &[("a", "h1")])
                .unwrap()
                .replace('\n', "\r\n")
        );
        assert!(!out.replace("\r\n", "").contains('\n'), "{out:?}");
        assert!(out.contains("content_hash = \"h1\"\r\n"), "{out:?}");
        // The note reads as it did before the pin.
        let note = |t: &str| match &plans::parse(t).unwrap().entries[0] {
            Entry::Own(o) => o.note.clone(),
            Entry::Include(_) => None,
        };
        assert_eq!(note(&out), note(&crlf));
    }

    // Unix only: checks the plan's mode bits and that a hard link keeps the
    // old bytes; Windows cannot rename over a file that is open or linked so.
    #[cfg(unix)]
    #[test]
    fn replace_file_renames_a_new_file_into_place() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.toml");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        // A hard link to the old file still sees the old bytes: the file was
        // replaced, not written over in place.
        let other = dir.path().join("hard");
        fs::hard_link(&path, &other).unwrap();
        // Leftovers of an interrupted pin of this plan go; a link with such a
        // name, another plan's leftover and other files stay.
        let leftover = dir.path().join(".a.toml.pin-1-0000beef-0.tmp");
        fs::write(&leftover, "half").unwrap();
        let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&leftover)
            .unwrap()
            .set_modified(hour_ago)
            .unwrap();
        // A pin running now keeps its file.
        let running = dir.path().join(".a.toml.pin-3-0000beef-0.tmp");
        fs::write(&running, "busy").unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let target = elsewhere.path().join("t");
        fs::write(&target, "keep").unwrap();
        let link = dir.path().join(".a.toml.pin-2-0000beef-0.tmp");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let other_plan = dir.path().join(".b.toml.pin-1-0000beef-0.tmp");
        fs::write(&other_plan, "b").unwrap();
        fs::File::options()
            .write(true)
            .open(&other_plan)
            .unwrap()
            .set_modified(hour_ago)
            .unwrap();
        let meta = fs::metadata(&path).unwrap();
        replace_file(&path, b"new", &meta).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(fs::read_to_string(&other).unwrap(), "old");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        // Nothing new is left beside it.
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert!(!leftover.exists());
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
        let mut want = vec![
            "a.toml".to_owned(),
            "hard".to_owned(),
            ".a.toml.pin-2-0000beef-0.tmp".to_owned(),
            ".a.toml.pin-3-0000beef-0.tmp".to_owned(),
            ".b.toml.pin-1-0000beef-0.tmp".to_owned(),
        ];
        want.sort();
        assert_eq!(names, want);
    }

    #[test]
    fn replace_file_leaves_the_target_alone_and_cleans_up_when_it_cannot() {
        let dir = tempfile::tempdir().unwrap();
        // A non-empty directory where the file should go: the rename fails.
        let path = dir.path().join("a.toml");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), "kept").unwrap();
        let meta = fs::metadata(dir.path()).unwrap();
        assert!(replace_file(&path, b"new", &meta).is_err());
        assert_eq!(fs::read_to_string(path.join("inside")).unwrap(), "kept");
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["a.toml"]);
    }

    #[test]
    fn write_hashes_does_not_turn_mixed_endings_into_crlf() {
        let text =
            "format = 1\r\ntitle = \"t\"\n\n[[step]]\nid = \"a\"\ntitle = \"A\"\nnote = \"n\"\n";
        let out = write_hashes(text, &[("a", "h1")]).unwrap();
        // Not turned into CRLF throughout: what `toml_edit` gives, as before.
        assert_eq!(out, set_hashes(text, &[("a", "h1")]).unwrap());
        assert!(
            out.contains("title = \"A\"\nnote = \"n\"\ncontent_hash = \"h1\"\n"),
            "{out:?}"
        );
    }

    #[test]
    fn the_template_includes_each_repositorys_paths_in_a_system() {
        let ids = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let one = template(
            "p",
            &ids(&["orientation", "core-abstractions", "area-deep-dive/a"]),
        );
        assert!(one.contains("include = \"orientation\"\n"));
        assert!(one.contains("include = \"core-abstractions\"\n"));
        let system = template(
            "p",
            &ids(&[
                "orientation",
                "core/orientation",
                "core/follow-request",
                "cli/area-deep-dive/a",
            ]),
        );
        for id in ["orientation", "core/follow-request"] {
            assert!(system.contains(&format!("include = \"{id}\"\n")), "{id}");
        }
        assert!(!system.contains("core/orientation"));
        assert!(!system.contains("cli/area-deep-dive/a\"\n\n"));
    }
}

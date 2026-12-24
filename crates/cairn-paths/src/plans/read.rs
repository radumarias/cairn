//! Listing and reading `.cairn/plans`: the one place the module touches the
//! file system.
//!
//! What is read and what is refused is in `crate::committed`.

use std::path::Path;

use super::parse::{PlanError, PlanFile, Reason, parse};
use super::{MAX_DIR_ENTRIES, MAX_PLAN_BYTES, MAX_PLAN_FILES, is_valid_name};
use crate::committed::{self, Folder, Refused};

/// Where plans live, relative to the repository root.
pub const PLANS_DIR: &str = ".cairn/plans";

const FOLDER: Folder = Folder {
    name: "plans",
    extension: ".toml",
    max_files: MAX_PLAN_FILES,
    max_entries: MAX_DIR_ENTRIES,
};

impl From<Refused> for Reason {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::LinkedDir => Self::LinkedDir,
            Refused::NotADir => Self::NotADir,
            Refused::DirUnreadable => Self::DirUnreadable,
            Refused::DirTooLarge => Self::DirTooLarge,
            Refused::NotAFile => Self::NotAFile,
            Refused::TooLarge => Self::TooLarge,
            Refused::FileUnreadable => Self::FileUnreadable,
        }
    }
}

/// What [`read_plans`] found for one plan file, or for the directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanInput {
    /// The file, relative to the repository root with `/`
    /// (`.cairn/plans/<file name>`), or the directory the input is about
    /// (`.cairn` or `.cairn/plans`). It comes from the file system: escape it
    /// before printing it on a terminal, and never put it in a path.
    pub file: String,
    /// The plan's name, when the file name follows the rule. `None` for a
    /// plan that only has a placeholder id.
    pub name: Option<String>,
    /// The plan, or why it could not be read.
    pub plan: Result<PlanFile, PlanError>,
}

impl PlanInput {
    fn placeholder(file: &str, reason: Reason) -> Self {
        Self {
            file: file.to_owned(),
            name: None,
            plan: Err(PlanError::whole(reason)),
        }
    }
}

/// The plans of the repository at `repo_root`, in the order of their file
/// names; an input about the directory as a whole comes alone, and one about
/// the files left unread comes last. Empty when there is no `.cairn/plans`.
pub fn read_plans(repo_root: &Path) -> Vec<PlanInput> {
    let found = match committed::list(repo_root, &FOLDER) {
        Ok(found) => found,
        Err((about, refused)) => return vec![PlanInput::placeholder(&about, refused.into())],
    };
    let mut out: Vec<PlanInput> = found
        .names
        .into_iter()
        .map(|file_name| {
            let file = format!("{PLANS_DIR}/{}", file_name.to_string_lossy());
            let stem = file_name
                .to_str()
                .and_then(|n| n.strip_suffix(".toml"))
                .filter(|n| is_valid_name(n));
            match stem {
                None => PlanInput::placeholder(&file, Reason::BadName),
                Some(name) => PlanInput {
                    file,
                    name: Some(name.to_owned()),
                    plan: read_file(&found.dir.join(&file_name))
                        .map_err(PlanError::whole)
                        .and_then(|text| text.and_then(|t| parse(&t))),
                },
            }
        })
        .collect();
    if found.unread > 0 {
        out.push(PlanInput::placeholder(
            PLANS_DIR,
            Reason::TooManyFiles(found.unread),
        ));
    }
    out
}

/// The text of the plan file at `path`, or why it is not read. The outer
/// error is about the file; the inner one is a text that is not UTF-8, at a
/// line.
fn read_file(path: &Path) -> Result<Result<String, PlanError>, Reason> {
    let bytes = committed::read(path, MAX_PLAN_BYTES)?;
    Ok(String::from_utf8(bytes).map_err(|e| {
        let good = &e.as_bytes()[..e.utf8_error().valid_up_to()];
        let line = good.iter().filter(|&&b| b == b'\n').count() + 1;
        PlanError {
            line: Some(u32::try_from(line).unwrap_or(u32::MAX)),
            reason: Reason::NotUtf8,
        }
    }))
}

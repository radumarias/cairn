//! The trail files of the repository (`cairn_paths::trail::files`) as they are
//! now.
//!
//! They are read for each request that needs them, so an edit shows at once.
//! What is in them is worked out again only when they have changed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use cairn_paths::atlas::Plan;
use cairn_paths::trail::files::{self, RawTrail, TrailFiles};

/// The most repositories whose files are kept. A server has one.
const MAX_KEPT: usize = 4;

/// The files, and what is worked out from them.
#[derive(Debug, Clone)]
pub(crate) struct Now {
    root: PathBuf,
    /// Changes when a file does.
    pub fingerprint: u64,
    pub files: Arc<TrailFiles>,
    /// What they say about the map.
    pub plan: Arc<Plan>,
}

static SEEN: Mutex<Vec<Now>> = Mutex::new(Vec::new());

/// The trail files of the repository at `root`. It reads them, so call it on a
/// blocking thread.
pub(crate) fn now(root: &Path) -> Now {
    let raw = files::read(root);
    let fingerprint = raw.fingerprint();
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(now) = seen
        .iter()
        .find(|n| n.fingerprint == fingerprint && n.root == root)
    {
        return now.clone();
    }
    let now = parsed(root, raw);
    seen.retain(|n| n.root != root);
    seen.truncate(MAX_KEPT - 1);
    seen.insert(0, now.clone());
    now
}

/// The same with `text` as the file `name`. It is not kept.
pub(crate) fn with(root: &Path, name: &str, text: &str) -> Now {
    let mut raw = files::read(root);
    raw.put(name, text);
    parsed(root, raw)
}

fn parsed(root: &Path, raw: RawTrail) -> Now {
    let fingerprint = raw.fingerprint();
    let files = raw.parse();
    Now {
        root: root.to_owned(),
        fingerprint,
        plan: Arc::new(files.plan()),
        files: Arc::new(files),
    }
}

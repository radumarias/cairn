//! `source_file` path normalisation, shared by the graph and the manifest.

use std::path::Path;

/// The repo roots whose absolute paths are made relative: `out_dir`'s parent as
/// given, and as canonicalised (a symlinked checkout). Empty when unknown.
pub(super) fn roots_for(out_dir: &Path) -> Vec<String> {
    let mut roots = Vec::new();
    let mut add = |p: Option<&Path>| {
        if let Some(p) = p.filter(|p| !p.as_os_str().is_empty()) {
            let r = slashes(&p.to_string_lossy());
            let r = r.trim_end_matches('/').to_owned();
            if !r.is_empty() && !roots.contains(&r) {
                roots.push(r);
            }
        }
    };
    add(out_dir.parent());
    let canon = out_dir.canonicalize().ok();
    add(canon.as_deref().and_then(Path::parent));
    roots
}

fn slashes(p: &str) -> String {
    p.replace('\\', "/")
}

/// Repo-relative `/` form: `\` to `/`, leading `./` removed, and the repo root
/// stripped from an absolute path under it. Other paths are left as they are.
pub(super) fn normalize(p: &str, roots: &[String]) -> String {
    let mut s = slashes(p);
    for root in roots {
        if let Some(rest) = s
            .strip_prefix(root.as_str())
            .and_then(|r| r.strip_prefix('/'))
        {
            s = rest.to_owned();
            break;
        }
    }
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_owned();
    }
    s
}

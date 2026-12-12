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
    // Windows: graphify is given the repository without the `\\?\` prefix
    // (see `engine::without_verbatim`), so it may write paths in that form.
    let plain = canon.map(crate::engine::without_verbatim);
    add(plain.as_deref().and_then(Path::parent));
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

#[cfg(all(test, windows))]
mod windows_tests {
    /// graphify, given the repository without `\\?\`, may write absolute
    /// paths in that form; they are still made relative.
    #[test]
    fn a_plain_drive_path_under_the_repo_is_made_relative() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("graphify-out");
        std::fs::create_dir(&out).unwrap();
        let roots = super::roots_for(&out);
        let plain = crate::engine::without_verbatim(dir.path().canonicalize().unwrap());
        let plain = plain.to_string_lossy().replace('\\', "/");
        assert!(!plain.starts_with("//?/"), "{plain}");
        assert!(roots.contains(&plain), "{roots:?}");
        assert_eq!(
            super::normalize(&format!("{plain}/src/a.rs"), &roots),
            "src/a.rs"
        );
    }
}

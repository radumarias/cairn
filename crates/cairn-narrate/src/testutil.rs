//! Helpers shared by this crate's unit tests.

use std::path::{Path, PathBuf};

/// Writes `script` as an executable named `name` in `dir` and returns its
/// path: a `/bin/sh` script, written under a temporary name, made executable,
/// then renamed.
#[cfg(unix)]
pub(crate) fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, script).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bin = dir.join(name);
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}

/// Windows: the same script as `<name>.sh`, run by Git for Windows' `sh`
/// from a `<name>.cmd` that `PATHEXT` lookup finds. `CAIRN_TEST_SH` names
/// another `sh.exe`.
#[cfg(windows)]
pub(crate) fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    let sh = std::env::var_os("CAIRN_TEST_SH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Git\bin\sh.exe"));
    assert!(sh.is_file(), "no sh at {}; set CAIRN_TEST_SH", sh.display());
    std::fs::write(dir.join(format!("{name}.sh")), script).unwrap();
    let tmp = dir.join(format!("{name}.tmp"));
    let cmd = format!(
        "@\"{}\" \"%~dp0{name}.sh\" %*\r\n@exit /b %ERRORLEVEL%\r\n",
        sh.display()
    );
    std::fs::write(&tmp, cmd).unwrap();
    let bin = dir.join(format!("{name}.cmd"));
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}

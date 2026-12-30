//! Remembers what an agent answered, so that a run of many requests that was
//! stopped goes on where it was.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cairn_agent::{AgentError, BoxFuture, Detection, Provider, Request, Response};
use serde_json::Value;

use crate::kept;

/// The folder of the answers, in the repository.
const FOLDER: [&str; 3] = [".cairn", "cache", "answers"];

/// The largest answer that is read back.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// An agent that is not asked the same thing twice. An answer is kept in
/// `.cairn/cache/answers/`, which is never committed, under the hash of all that
/// it depends on. A failure is not kept.
#[derive(Debug)]
pub struct Remembering<'a> {
    agent: &'a dyn Provider,
    /// `None` when there is no safe place for them.
    dir: Option<PathBuf>,
}

impl<'a> Remembering<'a> {
    /// `agent`, with its answers about the repository at `repo`.
    pub fn new(agent: &'a dyn Provider, repo: &Path) -> Self {
        Self {
            agent,
            dir: folder(repo).ok(),
        }
    }

    /// Forgets all answers about the repository at `repo`: what they were for is
    /// done.
    pub fn forget(repo: &Path) {
        let Ok(dir) = checked(repo) else { return };
        let files = fs::read_dir(&dir).into_iter().flatten().flatten();
        for file in files {
            let _ = fs::remove_file(file.path());
        }
        let _ = fs::remove_dir(dir);
    }

    fn file(&self, request: &Request) -> Option<PathBuf> {
        let about = serde_json::json!([
            self.agent.id(),
            request.model,
            request.effort,
            request.system,
            request.schema,
            request.prompt,
        ]);
        let name = blake3::hash(about.to_string().as_bytes()).to_hex();
        Some(self.dir.as_ref()?.join(format!("{name}.json")))
    }
}

/// The path of the folder. An error when a part of it is a link: a repository
/// can bring one along that leads out of it.
fn checked(repo: &Path) -> io::Result<PathBuf> {
    let mut dir = repo.to_owned();
    for name in FOLDER {
        dir.push(name);
        match fs::symlink_metadata(&dir) {
            Ok(m) if !m.is_dir() => return Err(io::ErrorKind::NotADirectory.into()),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(dir)
}

/// The folder, made when it is not there.
fn folder(repo: &Path) -> io::Result<PathBuf> {
    let dir = checked(repo)?;
    fs::create_dir_all(&dir)?;
    if let Some(cache) = dir.parent() {
        kept::ignore(cache);
    }
    Ok(dir)
}

fn read(file: &Path) -> Option<Value> {
    let is_plain = |m: fs::Metadata| m.is_file() && m.len() <= MAX_BYTES;
    fs::symlink_metadata(file)
        .ok()
        .filter(|m| is_plain(m.clone()))?;
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

impl Provider for Remembering<'_> {
    fn id(&self) -> &'static str {
        self.agent.id()
    }

    fn name(&self) -> &'static str {
        self.agent.name()
    }

    fn detect(&self) -> BoxFuture<'_, Detection> {
        self.agent.detect()
    }

    fn complete(&self, request: Request) -> BoxFuture<'_, Result<Response, AgentError>> {
        Box::pin(async move {
            let file = self.file(&request);
            if let Some(answer) = file.as_deref().and_then(read) {
                return Ok(Response::new(self.agent.id(), answer));
            }
            let response = self.agent.complete(request).await?;
            if let Some(file) = file {
                // Best effort: without it the request is made again.
                let _ = kept::write(&file, response.output.to_string().as_bytes());
            }
            Ok(response)
        })
    }
}

#[cfg(test)]
mod tests {
    use cairn_agent::ScriptedProvider;
    use serde_json::json;

    use super::*;

    fn request(prompt: &str) -> Request {
        Request::new(prompt, json!({"type": "object"}))
    }

    #[tokio::test]
    async fn the_same_thing_is_asked_once_until_it_is_forgotten() {
        let repo = tempfile::tempdir().unwrap();
        let limit = AgentError::LimitReached {
            provider: "scripted",
            message: String::new(),
        };
        let agent = ScriptedProvider::new([Err(limit), Ok(json!(1)), Ok(json!(2)), Ok(json!(3))]);
        let run = Remembering::new(&agent, repo.path());
        assert!(run.complete(request("a")).await.is_err());
        assert_eq!(run.complete(request("a")).await.unwrap().output, 1);
        // Another run finds it, and tells another model or prompt apart.
        let run = Remembering::new(&agent, repo.path());
        assert_eq!(run.complete(request("a")).await.unwrap().output, 1);
        let other = request("a").model("other");
        assert_eq!(run.complete(other).await.unwrap().output, 2);
        assert_eq!(agent.requests().len(), 3);
        let cache = repo.path().join(".cairn/cache");
        assert!(cache.join(".gitignore").is_file());
        Remembering::forget(repo.path());
        assert!(!cache.join("answers").exists());
        let run = Remembering::new(&agent, repo.path());
        assert_eq!(run.complete(request("a")).await.unwrap().output, 3);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn nothing_is_written_through_a_link() {
        let (repo, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::create_dir(repo.path().join(".cairn")).unwrap();
        std::os::unix::fs::symlink(outside.path(), repo.path().join(".cairn/cache")).unwrap();
        let agent = ScriptedProvider::new([Ok(json!(1))]);
        let run = Remembering::new(&agent, repo.path());
        assert_eq!(run.complete(request("a")).await.unwrap().output, 1);
        Remembering::forget(repo.path());
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}

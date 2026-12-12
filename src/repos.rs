use crate::config::Forge;
use anyhow::{Context, Result, ensure};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{path::Path, process::Command, sync::LazyLock};

#[derive(Clone, Debug)]
pub struct Remote {
    pub host: String,
    pub project: String,
    pub clone_url: String,
}

pub fn remote(raw: &str) -> Option<Remote> {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:(https?://|ssh://)(?:[^/@\s]*@)?([a-zA-Z0-9._-]+)(:\d+)?/|(?:[^/@:\s]+@)?([a-zA-Z0-9._-]+):)([^?#\s]+)").unwrap()
    });
    let caps = URL.captures(raw.trim())?;
    let host = caps.get(2).or(caps.get(4))?.as_str().to_lowercase();
    let path = caps[5].trim_end_matches('/');
    let project = path.strip_suffix(".git").unwrap_or(path);
    if host.starts_with(['-', '.'])
        || !project.contains('/')
        || project.split('/').any(|s| {
            matches!(s, "" | "." | "..")
                || s.contains(['\\', '@', ':'])
                || s.chars().any(char::is_control)
        })
    {
        return None;
    }
    let port = caps.get(3).map_or("", |p| p.as_str());
    let clone_url = match caps.get(1).map(|p| p.as_str()) {
        Some("ssh://") => format!("ssh://git@{host}{port}/{path}"),
        Some(proto) => format!("{proto}{host}{port}/{path}"),
        None => format!("git@{host}:{path}"),
    };
    Some(Remote {
        host,
        project: project.into(),
        clone_url,
    })
}
const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'.')
    .remove(b'-')
    .remove(b'_')
    .remove(b'~');
pub fn encode(s: &str) -> String {
    utf8_percent_encode(s, ESCAPE).to_string()
}
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Repo {
    pub path: String,
    pub branch: String,
    pub head: String,
    pub short: String,
    pub date: String,
    pub dirty: bool,
    pub origin: Option<String>,
    pub kind: Option<String>,
    pub project: String,
    pub site: Option<String>,
    pub commit_url: Option<String>,
    pub fallback: Option<String>,
}
impl Repo {
    fn set_site(&mut self, r: Remote, forges: &[Forge]) {
        let host = &r.host;
        let site = format!("https://{}/{}", host, encode(&r.project));
        self.origin = Some(site.clone());
        self.project = r.project;
        self.kind = forges
            .iter()
            .find(|f| host.eq_ignore_ascii_case(&f.host))
            .map(|f| f.kind.clone())
            .or_else(|| {
                if host == "github.com" {
                    Some("github".into())
                } else if host.contains("gitlab") {
                    Some("gitlab".into())
                } else {
                    None
                }
            });
        if self.kind.is_some() {
            let rev = self.fallback.as_ref().unwrap_or(&self.head);
            if !rev.is_empty() {
                self.commit_url = Some(format!("{site}{}/commit/{}", self.sep(), encode(rev)));
            }
            self.site = Some(site);
        }
    }
    fn sep(&self) -> &'static str {
        if self.kind.as_deref() == Some("gitlab") {
            "/-"
        } else {
            ""
        }
    }
    pub fn link(&self, path: &str, start: Option<u32>, end: Option<u32>) -> Option<String> {
        let rev = self.fallback.as_ref().unwrap_or(&self.head);
        if rev.is_empty() {
            return None;
        }
        let mut url = format!(
            "{}{}/blob/{}/{}",
            self.site.as_ref()?,
            self.sep(),
            encode(rev),
            encode(path)
        );
        if let Some(n) = start {
            url.push_str(&format!("#L{n}"));
            if let Some(m) = end
                && m > n
            {
                url.push_str(&format!(
                    "-{}{m}",
                    if self.sep().is_empty() { "L" } else { "" }
                ));
            }
        }
        Some(url)
    }
}

pub fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .current_dir(dir)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout)
            .trim_end_matches('\n')
            .to_string()
    })
}
fn inspect(root: &Path, dir: &Path, forges: &[Forge]) -> Option<Repo> {
    let get = |args: &[&str]| git(dir, args).unwrap_or_default();
    if git(dir, &["rev-parse", "--is-inside-work-tree"])?.trim() != "true" {
        return None;
    }
    let mut r = Repo {
        path: dir.strip_prefix(root).ok()?.to_string_lossy().into(),
        branch: get(&["branch", "--show-current"]),
        head: get(&["rev-parse", "--verify", "HEAD"]),
        short: get(&["rev-parse", "--short", "HEAD"]),
        date: get(&["log", "-1", "--format=%cI"]),
        dirty: !get(&["status", "--porcelain"]).is_empty(),
        ..Default::default()
    };
    if r.path.is_empty() {
        r.path = ".".into();
    }
    if let Some(origin) = remote(&get(&["config", "--get", "remote.origin.url"])) {
        if !r.head.is_empty() && get(&["branch", "-r", "--contains", "HEAD"]).is_empty() {
            let upstream = get(&["rev-parse", "--abbrev-ref", "@{upstream}"]);
            let branch = upstream
                .split_once('/')
                .map(|(_, b)| b)
                .unwrap_or(&r.branch);
            r.fallback = Some(branch.to_string());
        }
        r.set_site(origin, forges);
    }
    if r.branch.is_empty() {
        r.branch = "Detached HEAD".into();
    }
    Some(r)
}
pub fn skip(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "target" | "vendor")
}
pub fn scan(root: &Path, forges: &[Forge]) -> Result<Vec<Repo>> {
    ensure!(
        root.is_dir() && root.canonicalize()? == root,
        "The workspace folder is missing or moved."
    );
    let mut pending = vec![(root.to_owned(), 0)];
    let mut repos = vec![];
    while let Some((dir, depth)) = pending.pop() {
        if dir.join(".git").exists()
            && let Some(r) = inspect(root, &dir, forges)
        {
            repos.push(r);
        }
        if depth < 3
            && let Ok(children) = dir.read_dir()
        {
            for child in children.flatten() {
                if !skip(&child.file_name().to_string_lossy())
                    && child.file_type().is_ok_and(|t| t.is_dir())
                {
                    pending.push((child.path(), depth + 1));
                }
            }
        }
    }
    repos.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(repos)
}
pub fn root(path: &str) -> Result<String> {
    let p = Path::new(path);
    ensure!(
        p.is_absolute() && p.is_dir(),
        "Enter the absolute path of a folder on this server."
    );
    p.canonicalize()?
        .to_str()
        .map(String::from)
        .context("Use a folder with a UTF8 path.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        for url in [
            "git@github.com:org/repo.git",
            "https://github.com/org/repo",
            "https://person:secret@github.com/org/repo.git?token=hidden",
            "ssh://git@github.com:22/org/repo.git",
        ] {
            let mut r = Repo {
                head: "abc".into(),
                ..Default::default()
            };
            r.set_site(remote(url).unwrap(), &[]);
            assert_eq!(r.origin.as_deref().unwrap(), "https://github.com/org/repo");
            assert_eq!(
                r.link("a b/#t.rs", Some(10), Some(20)).unwrap(),
                "https://github.com/org/repo/blob/abc/a%20b/%23t.rs#L10-L20"
            );
            assert_eq!(
                r.commit_url.unwrap(),
                "https://github.com/org/repo/commit/abc"
            );
        }
        let mut r = Repo {
            head: "abc".into(),
            ..Default::default()
        };
        r.set_site(
            remote("ssh://git@gitlab.example:444/g/sub/r.git").unwrap(),
            &[],
        );
        assert_eq!(
            r.commit_url.as_deref(),
            Some("https://gitlab.example/g/sub/r/-/commit/abc")
        );
        r.fallback = Some("main".into());
        assert_eq!(
            r.link("x", Some(2), Some(7)).unwrap(),
            "https://gitlab.example/g/sub/r/-/blob/main/x#L2-7"
        );
        assert!(remote("file:///etc/passwd").is_none());
        assert!(remote("git@host:g/..").is_none());
    }
}

#[test]
fn forge_overrides_and_branch_fallback() {
    let remote = remote("https://code.internal/team/sub/repo.git").unwrap();
    let mut repo = Repo {
        head: "abc".into(),
        fallback: Some("trunk".into()),
        ..Default::default()
    };
    repo.set_site(remote.clone(), &[]);
    assert!(repo.link("a", None, None).is_none());
    repo.set_site(
        remote,
        &[Forge {
            host: "code.internal".into(),
            kind: "gitlab".into(),
        }],
    );
    assert_eq!(
        repo.link("dir/a&b", Some(3), None).unwrap(),
        "https://code.internal/team/sub/repo/-/blob/trunk/dir/a%26b#L3"
    );
}

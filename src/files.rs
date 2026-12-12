use crate::repos::{self, Repo};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use rustix::fs::{Mode, OFlags, openat};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

fn parse(candidate: &str) -> (&str, Option<u32>, Option<u32>) {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?::|#L)([1-9][0-9]*)(?:-L?([1-9][0-9]*)|:[0-9]+)?$").unwrap()
    });
    let s = candidate.trim();
    if let Some(c) = LINE.captures(s) {
        let start = c[1].parse().ok();
        let end = c.get(2).and_then(|v| v.as_str().parse().ok()).or(start);
        (&s[..c.get(0).unwrap().start()], start, end)
    } else {
        (s, None, None)
    }
}
fn valid(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path
            .components()
            .any(|c| c == Component::ParentDir || c.as_os_str().eq_ignore_ascii_case(".git"))
}
fn checked(root: &Path, path: &Path) -> Option<PathBuf> {
    if !valid(path) || (path.is_absolute() && !path.starts_with(root)) {
        return None;
    }
    let full = root.join(path).canonicalize().ok()?;
    let relative = full.strip_prefix(root).ok()?;
    (valid(relative) && full.is_file()).then(|| relative.to_owned())
}

// Open the canonical components one by one. A concurrent symlink swap must not
// turn a successful check into a read outside the workspace.
pub fn read(root: &Path, path: &str, image: bool) -> Result<(String, &'static str, Vec<u8>)> {
    let path =
        checked(root, Path::new(path)).context("Choose a regular file inside this workspace.")?;
    let mut fd = File::open("/")?;
    for part in root.join(&path).components() {
        if let Component::Normal(name) = part {
            fd = openat(
                fd,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )?
            .into();
        }
    }
    ensure!(fd.metadata()?.is_file(), "Choose a regular file.");
    let limit = if image { 32 * 1024 * 1024 } else { 1024 * 1024 };
    let mut bytes = vec![];
    fd.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "This file is larger than {} MB.",
        limit >> 20
    );
    let mime = if image {
        match path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_lowercase()
            .as_str()
        {
            "png" if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => "image/png",
            "jpg" | "jpeg" if bytes.starts_with(&[255, 216, 255]) => "image/jpeg",
            "webp" if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => {
                "image/webp"
            }
            "gif" if bytes.starts_with(b"GIF8") => "image/gif",
            "svg" if std::str::from_utf8(&bytes).is_ok_and(|s| s.contains("<svg")) => {
                "image/svg+xml"
            }
            _ => bail!("Choose a PNG, JPEG, GIF, WebP or SVG image."),
        }
    } else {
        ensure!(
            !bytes.contains(&0) && std::str::from_utf8(&bytes).is_ok(),
            "This file is binary or does not contain UTF8 text."
        );
        "text/plain; charset=utf-8"
    };
    Ok((path.to_string_lossy().into(), mime, bytes))
}

#[derive(Default)]
pub struct Index(Mutex<HashMap<PathBuf, CachedFiles>>);
type CachedFiles = (String, Arc<Vec<PathBuf>>);
impl Index {
    fn tracked(&self, dir: &Path, head: &str) -> Arc<Vec<PathBuf>> {
        if let Some((cached, list)) = self.0.lock().unwrap().get(dir)
            && cached == head
        {
            return list.clone();
        }
        let files = Arc::new(
            repos::git(dir, &["ls-files", "-z"])
                .unwrap_or_default()
                .split_terminator('\0')
                .map(PathBuf::from)
                .collect(),
        );
        self.0
            .lock()
            .unwrap()
            .insert(dir.into(), (head.into(), Arc::clone(&files)));
        files
    }
    fn find(&self, root: &Path, repos: &[Repo], p: &Path) -> Option<PathBuf> {
        if !valid(p) {
            return None;
        }
        if let Some(file) = checked(root, p) {
            return Some(file);
        }
        if p.is_absolute() || root.join(p).symlink_metadata().is_ok() {
            return None;
        }
        let mut direct = repos
            .iter()
            .filter_map(|r| checked(root, &Path::new(&r.path).join(p)));
        if let Some(found) = direct.next() {
            return direct.next().is_none().then_some(found);
        }
        let mut found = None;
        for r in repos {
            let dir = root.join(&r.path);
            if dir.canonicalize().ok().as_deref() != Some(&dir) {
                continue;
            }
            for file in self.tracked(&dir, &r.head).iter() {
                if file.ends_with(p)
                    && let Some(f) = checked(root, &dir.join(file))
                {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(f);
                }
            }
        }
        found
    }
    pub fn resolve(&self, root: &Path, repos: &[Repo], candidate: &str) -> Value {
        let (name, start, end) = parse(candidate);
        let Some(file) = self.find(root, repos, Path::new(name)) else {
            return json!({"found":false});
        };
        let repo = repos
            .iter()
            .filter(|r| r.path == "." || file.starts_with(&r.path))
            .max_by_key(|r| r.path.len());
        let url = repo.and_then(|r| {
            r.link(
                file.strip_prefix(&r.path).unwrap_or(&file).to_str()?,
                start,
                end,
            )
        });
        json!({"found":true,"path":file,"start":start,"end":end,"repo":repo,"url":url})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn lines() {
        for (s, n) in [
            ("p:12", 12),
            ("p:12:5", 12),
            ("p:12-30", 30),
            ("p#L12", 12),
            ("p#L12-L30", 30),
        ] {
            assert_eq!(parse(s), ("p", Some(12), Some(n)));
        }
        assert_eq!(parse("p"), ("p", None, None));
    }
    #[test]
    fn paths() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let root = base.join("root");
        let repo = root.join("app");
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(repo.join("src/test"), "ok").unwrap();
        fs::write(base.join("outside"), "hidden").unwrap();
        symlink(base.join("outside"), root.join("test")).unwrap();
        symlink(&base, root.join("escape")).unwrap();
        repos::git(&repo, &["init", "-q"]).unwrap();
        repos::git(&repo, &["add", "src"]).unwrap();
        let repos = repos::scan(&root, &[]).unwrap();
        let index = Index::default();
        for bad in [
            "../outside",
            "test",
            "escape/outside",
            "app/../app/src/test",
            "app/.git/config",
            base.join("outside").to_str().unwrap(),
        ] {
            assert!(read(&root, bad, false).is_err());
            assert!(read(&root, bad, true).is_err());
            assert_eq!(index.resolve(&root, &repos, bad)["found"], false);
        }
        fs::remove_file(root.join("test")).unwrap();
        for s in [
            "test:12",
            "src/test",
            "app/src/test",
            repo.join("src/test").to_str().unwrap(),
        ] {
            assert_eq!(index.resolve(&root, &repos, s)["path"], "app/src/test");
        }
        assert_eq!(read(&root, "app/src/test", false).unwrap().2, b"ok");
        fs::write(root.join("invalid.png"), b"\0").unwrap();
        assert!(read(&root, "invalid.png", true).is_err());
        assert!(read(&root, "invalid.png", false).is_err());
    }
}

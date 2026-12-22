//! Git access for preflight (and, later, the `version` branch/commit flow).
//!
//! Preflight derives each package's state from its last version tag matching the configured tag
//! format. That access is behind the [`RepoState`] trait so the rule engine can be unit-tested
//! with a fake, while [`GitRepo`] provides the real `git`-backed implementation.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

/// Subject prefix of the commit `version` creates. Commits carrying it only move versions, ranges,
/// changelogs and lockfiles, so they are left out of "has this package changed since its tag":
/// a release that updates a dev-dependency range in a package it does not bump must not leave that
/// package looking changed-but-unnoted on the next run.
pub const RELEASE_COMMIT_PREFIX: &str = "chore(release): ";

/// `git log`/`rev-list` arguments that skip release commits. `(` is literal in git's default
/// basic regex, so the prefix needs no escaping.
const SKIP_RELEASE_COMMITS: [&str; 2] = ["--invert-grep", "--grep=^chore(release): "];

/// Read-only repository state preflight needs.
pub trait RepoState {
    /// The highest-versioned tag matching any configured tag format, or `None` if it has never
    /// shipped.
    fn last_tag(&self, pkg_name: &str, tag_formats: &[String]) -> Result<Option<String>>;

    /// The version of the highest **stable** (non-prerelease) tag, or `None` if the package has
    /// never shipped a stable release.
    ///
    /// The stable and prerelease lines advance independently: a package whose manifest sits at
    /// `1.0.0-beta.3` still has a stable head of `0.13.0` to cut a `0.14.0` from. Defaults to
    /// `None` so a caller falls back to the manifest version — i.e. the single-line behaviour.
    fn last_stable_version(
        &self,
        pkg_name: &str,
        tag_formats: &[String],
    ) -> Result<Option<String>> {
        let _ = (pkg_name, tag_formats);
        Ok(None)
    }

    /// Number of commits since `tag` that touched `pkg_dir` (scoped to the package directory,
    /// so shared root files like the lockfile or CI config don't falsely dirty it).
    fn commit_count_since(&self, tag: &str, pkg_dir: &Path) -> Result<usize>;

    /// Files changed since `tag` that touched `pkg_dir`, returned relative to that package
    /// directory so package-specific ignore globs can be evaluated naturally.
    fn changed_files_since(&self, tag: &str, pkg_dir: &Path) -> Result<Vec<PathBuf>>;

    /// Get the formatted commits touching `pkg_dir` since `tag` (or all if None).
    fn commits_since(&self, tag: Option<&str>, pkg_dir: &Path) -> Result<String>;
}

/// The real `git`-backed implementation, rooted at the repository root.
pub struct GitRepo {
    root: PathBuf,
}

impl GitRepo {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

/// The repository's object format — `sha1` or `sha256` — or `None` outside a git repository.
pub fn object_format(root: &Path) -> Option<String> {
    run_git(root, &["rev-parse", "--show-object-format"])
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|format| !format.is_empty())
}

pub fn short_hash(root: &Path) -> Result<String> {
    let out = run_git(root, &["rev-parse", "--short", "HEAD"])?;
    Ok(out.trim().to_string())
}

impl RepoState for GitRepo {
    fn last_tag(&self, pkg_name: &str, tag_formats: &[String]) -> Result<Option<String>> {
        let stdout = run_git(&self.root, &["tag", "--list"])?;
        let best = stdout
            .lines()
            .flat_map(|line| {
                tag_formats.iter().filter_map(move |format| {
                    let version = version_from_tag(line, format, pkg_name)?;
                    // `parse_semver` drops the prerelease suffix, so `v2.0.0`, `v2.0.0-rc.9` and
                    // `v2.0.0-rc.10` tie on it. Semver's own order breaks the tie: the stable tag
                    // is highest, and `rc.10` is above `rc.9` although it sorts below as text.
                    parse_semver(version).map(|sv| (sv, prerelease_of(version), line.to_string()))
                })
            })
            .max_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)))
            .map(|(_, _, tag)| tag);
        Ok(best)
    }

    fn last_stable_version(
        &self,
        pkg_name: &str,
        tag_formats: &[String],
    ) -> Result<Option<String>> {
        let stdout = run_git(&self.root, &["tag", "--list"])?;
        let best = stdout
            .lines()
            .flat_map(|line| {
                tag_formats.iter().filter_map(move |format| {
                    let version = version_from_tag(line, format, pkg_name)?;
                    // Prerelease tags belong to the other line and must not decide the stable head:
                    // `1.0.0-beta.3` sorts above `0.13.0` on the semver key, so filter before max.
                    if version.contains('-') {
                        return None;
                    }
                    parse_semver(version).map(|sv| (sv, version.to_string()))
                })
            })
            .max_by_key(|(sv, _)| *sv)
            .map(|(_, version)| version);
        Ok(best)
    }

    fn commit_count_since(&self, tag: &str, pkg_dir: &Path) -> Result<usize> {
        // Use a repo-relative pathspec so git accepts it regardless of the cwd.
        let pathspec = repo_pathspec(&self.root, pkg_dir)?;
        let range = format!("{tag}..HEAD");
        let mut args = vec!["rev-list", "--count", &range];
        args.extend(SKIP_RELEASE_COMMITS);
        args.extend(["--", pathspec]);
        let stdout = run_git(&self.root, &args)?;
        Ok(stdout.trim().parse().unwrap_or(0))
    }

    fn changed_files_since(&self, tag: &str, pkg_dir: &Path) -> Result<Vec<PathBuf>> {
        let pathspec = repo_pathspec(&self.root, pkg_dir)?;
        let range = format!("{tag}..HEAD");
        let stdout = run_git(&self.root, &["diff", "--name-only", &range, "--", pathspec])?;
        let pkg_rel = repo_pathspec(&self.root, pkg_dir)?;
        let pkg_prefix = if pkg_rel == "." {
            None
        } else {
            Some(format!("{pkg_rel}/"))
        };

        Ok(stdout
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| match &pkg_prefix {
                Some(prefix) => line.strip_prefix(prefix).unwrap_or(line),
                None => line,
            })
            .map(PathBuf::from)
            .collect())
    }

    fn commits_since(&self, tag: Option<&str>, pkg_dir: &Path) -> Result<String> {
        let pathspec = repo_pathspec(&self.root, pkg_dir)?;
        let range = match tag {
            Some(t) => format!("{t}..HEAD"),
            None => "HEAD".to_string(),
        };
        let mut args = vec!["log", &range, "--pretty=format:* %s"];
        args.extend(SKIP_RELEASE_COMMITS);
        args.extend(["--", pathspec]);
        let stdout = run_git(&self.root, &args)?;
        Ok(stdout.trim().to_string())
    }
}

fn repo_pathspec<'a>(root: &Path, path: &'a Path) -> Result<&'a str> {
    let rel = path.strip_prefix(root).unwrap_or(path);
    if rel.as_os_str().is_empty() {
        return Ok(".");
    }
    rel.to_str()
        .with_context(|| format!("non-UTF-8 package path: {}", rel.display()))
}

/// Mutating git operations used by the `version` command's branch/commit/push flow.
pub trait GitOps {
    /// Bring local tags up to date with `origin`. Release history is read from tags, so a clone
    /// missing the tags CI pushed would see shipped packages as first releases. Returns `false`
    /// when there is no `origin` to fetch from, leaving local tags as the only history.
    fn fetch_tags(&self) -> Result<bool>;
    fn is_clean(&self) -> Result<bool>;
    fn current_branch(&self) -> Result<String>;
    /// Whether a branch of this name exists, here or on `origin`.
    fn branch_exists(&self, _name: &str) -> Result<bool> {
        Ok(false)
    }
    fn create_branch(&self, name: &str) -> Result<()>;
    fn checkout_branch(&self, name: &str) -> Result<()>;
    fn diff_stat(&self) -> Result<String>;
    fn reset_hard(&self) -> Result<()>;
    fn add_all(&self) -> Result<()>;
    fn commit(&self, message: &str) -> Result<()>;
    fn push_branch(&self, name: &str) -> Result<()>;
    fn create_tag(&self, name: &str) -> Result<()>;
    fn push_tag(&self, name: &str) -> Result<()>;
    /// Whether a tag with this exact name already exists locally. Used to keep `publish`'s
    /// tagging step idempotent so a forward-resume never tries to recreate an existing tag.
    fn tag_exists(&self, name: &str) -> Result<bool>;
    /// Switch back to the release's default branch (`branch`) and update it from its upstream.
    fn return_to_default_branch(&self, branch: &str) -> Result<()>;
    /// Delete a local release branch after it has been pushed.
    fn delete_local_branch(&self, name: &str) -> Result<()>;
}

impl GitOps for GitRepo {
    fn fetch_tags(&self) -> Result<bool> {
        if run_git(&self.root, &["remote", "get-url", "origin"]).is_err() {
            return Ok(false);
        }
        run_git(&self.root, &["fetch", "--quiet", "--tags", "origin"])?;
        Ok(true)
    }

    fn is_clean(&self) -> Result<bool> {
        Ok(run_git(&self.root, &["status", "--porcelain"])?
            .trim()
            .is_empty())
    }

    fn current_branch(&self) -> Result<String> {
        Ok(run_git(&self.root, &["rev-parse", "--abbrev-ref", "HEAD"])?
            .trim()
            .to_string())
    }

    fn branch_exists(&self, name: &str) -> Result<bool> {
        let full = format!("refs/heads/{name}");
        if run_git(&self.root, &["show-ref", "--verify", "--quiet", &full]).is_ok() {
            return Ok(true);
        }
        if run_git(&self.root, &["remote", "get-url", "origin"]).is_err() {
            return Ok(false);
        }
        Ok(
            !run_git(&self.root, &["ls-remote", "--heads", "origin", &full])?
                .trim()
                .is_empty(),
        )
    }

    fn create_branch(&self, name: &str) -> Result<()> {
        run_git(&self.root, &["checkout", "-B", name]).map(|_| ())
    }

    fn checkout_branch(&self, name: &str) -> Result<()> {
        run_git(&self.root, &["checkout", name]).map(|_| ())
    }

    fn diff_stat(&self) -> Result<String> {
        run_git(&self.root, &["diff", "--stat"])
    }

    fn reset_hard(&self) -> Result<()> {
        run_git(&self.root, &["reset", "--hard"]).map(|_| ())
    }

    fn add_all(&self) -> Result<()> {
        run_git(&self.root, &["add", "-A"]).map(|_| ())
    }

    fn commit(&self, message: &str) -> Result<()> {
        run_git(&self.root, &["commit", "-q", "-m", message]).map(|_| ())
    }

    fn push_branch(&self, name: &str) -> Result<()> {
        run_git(&self.root, &["push", "--set-upstream", "origin", name]).map(|_| ())
    }

    fn create_tag(&self, name: &str) -> Result<()> {
        run_git(&self.root, &["tag", name]).map(|_| ())
    }

    fn push_tag(&self, name: &str) -> Result<()> {
        let refspec = format!("refs/tags/{name}");
        run_git(&self.root, &["push", "origin", &refspec]).map(|_| ())
    }

    fn tag_exists(&self, name: &str) -> Result<bool> {
        Ok(!run_git(&self.root, &["tag", "--list", name])?
            .trim()
            .is_empty())
    }

    fn return_to_default_branch(&self, branch: &str) -> Result<()> {
        run_git(&self.root, &["switch", branch])?;
        run_git(&self.root, &["pull", "--tags"])?;
        Ok(())
    }

    fn delete_local_branch(&self, name: &str) -> Result<()> {
        run_git(&self.root, &["branch", "-D", name]).map(|_| ())
    }
}

fn run_git(root: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .with_context(|| format!("failed to run `git {}`", args.join(" ")))?;
    if !out.status.success() {
        bail!(
            "`git {}` failed:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub(crate) fn version_from_tag<'a>(
    tag: &'a str,
    tag_format: &str,
    pkg_name: &str,
) -> Option<&'a str> {
    let (before_version, after_version) = tag_format.split_once("{version}")?;
    let prefix = before_version.replace("{name}", pkg_name);
    let suffix = after_version.replace("{name}", pkg_name);
    tag.strip_prefix(&prefix)?.strip_suffix(&suffix)
}

/// The prerelease part of a version, in semver order; empty, which ranks highest, for a stable one.
fn prerelease_of(version: &str) -> semver::Prerelease {
    version
        .split('+')
        .next()
        .and_then(|v| v.split_once('-'))
        .and_then(|(_, pre)| semver::Prerelease::new(pre).ok())
        .unwrap_or(semver::Prerelease::EMPTY)
}

/// Parse the `x.y.z` core of a version (ignoring any pre-release suffix) into a comparable tuple.
pub fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.split('-').next().unwrap_or(version);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }

    fn commit_all(dir: &Path, msg: &str) {
        git(dir, &["add", "-A"]);
        git(
            dir,
            &[
                "-c",
                "user.email=t@t",
                "-c",
                "user.name=Test",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                msg,
            ],
        );
    }

    fn write(path: PathBuf, content: &str) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn last_tag_picks_highest_and_commit_count_is_path_scoped() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        git(root, &["init", "-q"]);

        let pkg_dir = root.join("packages/a");
        write(pkg_dir.join("package.json"), r#"{ "name": "a" }"#);
        commit_all(root, "init a");
        git(root, &["tag", "a@1.0.0"]);
        git(root, &["tag", "a@1.2.0"]);
        git(root, &["tag", "a@1.10.0"]); // numeric, not lexical, ordering

        let repo = GitRepo::new(root);
        assert_eq!(
            repo.last_tag("a", &["{name}@{version}".to_string()])
                .unwrap()
                .as_deref(),
            Some("a@1.10.0")
        );
        assert_eq!(
            repo.last_tag("ghost", &["{name}@{version}".to_string()])
                .unwrap(),
            None
        );
        git(root, &["tag", "v2.0.0"]);
        git(root, &["tag", "v1.9.0"]);
        assert_eq!(
            repo.last_tag("a", &["v{version}".to_string()])
                .unwrap()
                .as_deref(),
            Some("v2.0.0")
        );
        assert_eq!(
            repo.last_tag(
                "a",
                &["v{version}".to_string(), "{name}@{version}".to_string()]
            )
            .unwrap()
            .as_deref(),
            Some("v2.0.0")
        );

        // A commit touching only a root file must NOT count against the package.
        write(root.join("pnpm-lock.yaml"), "lock: 1\n");
        commit_all(root, "touch root lockfile");
        assert_eq!(repo.commit_count_since("a@1.10.0", &pkg_dir).unwrap(), 0);
        assert_eq!(repo.commit_count_since("v2.0.0", root).unwrap(), 1);
        assert!(repo
            .commits_since(Some("v2.0.0"), root)
            .unwrap()
            .contains("touch root lockfile"));

        // A commit touching the package dir does count.
        write(pkg_dir.join("index.js"), "// code\n");
        commit_all(root, "change package a");
        assert_eq!(repo.commit_count_since("a@1.10.0", &pkg_dir).unwrap(), 1);
        assert_eq!(
            repo.changed_files_since("a@1.10.0", &pkg_dir).unwrap(),
            vec![PathBuf::from("index.js")]
        );
    }

    #[test]
    fn fetch_tags_pulls_tags_that_exist_only_on_origin() {
        let tmp = tempfile::tempdir().unwrap();
        let remote = tmp.path().join("remote.git");
        let root = tmp.path().join("work");
        fs::create_dir_all(&root).unwrap();
        git(
            tmp.path(),
            &["init", "-q", "--bare", remote.to_str().unwrap()],
        );
        git(&root, &["init", "-q"]);
        write(root.join("f"), "x");
        commit_all(&root, "init");

        let repo = GitRepo::new(&root);
        // No remote yet: nothing to fetch, local tags stand.
        assert!(!repo.fetch_tags().unwrap());

        git(
            &root,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(&root, &["tag", "a@0.1.0"]);
        git(
            &root,
            &["push", "-q", "origin", "HEAD:refs/heads/main", "--tags"],
        );
        // The clone lost the tag CI pushed (the "first release" trap).
        git(&root, &["tag", "-d", "a@0.1.0"]);
        assert!(!repo.tag_exists("a@0.1.0").unwrap());

        assert!(repo.fetch_tags().unwrap());
        assert!(repo.tag_exists("a@0.1.0").unwrap());
    }

    /// A release that only moved a dev-dependency range in `b` must not leave `b` looking
    /// changed-but-unnoted on the next run.
    #[test]
    fn release_commits_do_not_count_as_package_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        git(root, &["init", "-q"]);
        let pkg_dir = root.join("crates/b");
        write(
            pkg_dir.join("Cargo.toml"),
            "[dev-dependencies]\na = \"0.1.0\"\n",
        );
        commit_all(root, "init b");
        git(root, &["tag", "b@0.1.0"]);

        write(
            pkg_dir.join("Cargo.toml"),
            "[dev-dependencies]\na = \"0.2.0\"\n",
        );
        commit_all(root, "chore(release): a@0.2.0");

        let repo = GitRepo::new(root);
        assert_eq!(repo.commit_count_since("b@0.1.0", &pkg_dir).unwrap(), 0);
        assert_eq!(repo.commits_since(Some("b@0.1.0"), &pkg_dir).unwrap(), "");

        write(pkg_dir.join("lib.rs"), "// code\n");
        commit_all(root, "feat: change b");
        assert_eq!(repo.commit_count_since("b@0.1.0", &pkg_dir).unwrap(), 1);
    }

    #[test]
    fn last_stable_version_ignores_a_higher_prerelease_line() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        git(root, &["init", "-q"]);
        write(root.join("packages/a/package.json"), r#"{ "name": "a" }"#);
        commit_all(root, "init a");
        git(root, &["tag", "a@0.13.0"]);
        git(root, &["tag", "a@1.0.0-beta.3"]);

        let repo = GitRepo::new(root);
        let formats = ["{name}@{version}".to_string()];
        // `last_tag` tracks the newest tag of either line; the stable head skips the beta.
        assert_eq!(
            repo.last_tag("a", &formats).unwrap().as_deref(),
            Some("a@1.0.0-beta.3")
        );
        assert_eq!(
            repo.last_stable_version("a", &formats).unwrap().as_deref(),
            Some("0.13.0")
        );
    }

    #[test]
    fn last_stable_version_is_none_when_only_prereleases_shipped() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        git(root, &["init", "-q"]);
        write(root.join("packages/a/package.json"), r#"{ "name": "a" }"#);
        commit_all(root, "init a");
        git(root, &["tag", "a@1.0.0-beta.0"]);

        let repo = GitRepo::new(root);
        assert_eq!(
            repo.last_stable_version("a", &["{name}@{version}".to_string()])
                .unwrap(),
            None
        );
    }

    #[test]
    fn last_tag_prefers_the_stable_tag_over_a_same_version_prerelease() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        git(root, &["init", "-q"]);
        write(root.join("f"), "x");
        commit_all(root, "init");

        // Same core version as both a prerelease and a stable release. `git tag --list` sorts
        // these lexically (`v3.0.0` before `v3.0.0-rc.1`), so without a tie-break the pick would
        // depend on that order; the stable tag must win regardless.
        git(root, &["tag", "v3.0.0-rc.1"]);
        git(root, &["tag", "v3.0.0"]);

        let repo = GitRepo::new(root);
        assert_eq!(
            repo.last_tag("a", &["v{version}".to_string()])
                .unwrap()
                .as_deref(),
            Some("v3.0.0")
        );
    }

    #[test]
    fn last_tag_orders_prereleases_by_number() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        git(root, &["init", "-q"]);
        write(root.join("f"), "x");
        commit_all(root, "init");
        for tag in ["v1.0.0-beta.11", "v1.0.0-rc.9", "v1.0.0-rc.10"] {
            git(root, &["tag", tag]);
        }
        let last = GitRepo::new(root).last_tag("a", &["v{version}".to_string()]);
        assert_eq!(last.unwrap().as_deref(), Some("v1.0.0-rc.10"));
    }

    #[test]
    fn a_branch_exists_locally_or_on_origin_by_its_full_name() {
        let tmp = tempfile::tempdir().unwrap();
        let (origin, root) = (tmp.path().join("origin.git"), tmp.path().join("repo"));
        fs::create_dir_all(&root).unwrap();
        git(tmp.path(), &["init", "-q", "--bare", "origin.git"]);
        git(&root, &["init", "-q"]);
        write(root.join("f"), "x");
        commit_all(&root, "init");
        let repo = GitRepo::new(&root);
        assert!(!repo.branch_exists("release/1").unwrap(), "no origin");

        git(&root, &["branch", "release/1"]);
        assert!(repo.branch_exists("release/1").unwrap(), "local");
        git(
            &root,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        git(&root, &["push", "-q", "origin", "release/1:release/2"]);
        git(&root, &["push", "-q", "origin", "release/1:x/release/3"]);
        assert!(repo.branch_exists("release/2").unwrap(), "only on origin");
        assert!(!repo.branch_exists("release/3").unwrap(), "a longer name");
    }
}

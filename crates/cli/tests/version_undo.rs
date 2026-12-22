//! A `version` run that fails before its commit must leave the repo as it found it. Real git and
//! the real npm adapter; only the package manager, the forge and the prompt are fake.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Result};

use otf_release_adapters::npm::{CommandOutput, CommandRunner, NpmAdapter};
use otf_release_core::adapter::Bump;
use otf_release_core::config::{Hooks, ReleaseConfig};
use otf_release_core::forge::Forge;
use otf_release_core::git::GitRepo;
use otf_release_core::hooks::HookRunner;
use otf_release_core::prompt::{Candidate, Prompt};
use otf_release_core::version::{self, VersionOptions};

/// The package manager: writes a new, untracked lockfile, then succeeds or fails.
struct Install {
    succeeds: bool,
}
impl CommandRunner for Install {
    fn run(&self, _program: &str, _args: &[&str], cwd: &Path) -> Result<CommandOutput> {
        fs::write(cwd.join("package-lock.json"), "{}\n")?;
        Ok(CommandOutput {
            success: self.succeeds,
            stdout: String::new(),
            stderr: "registry unreachable".into(),
        })
    }
}

struct Answer(bool);
impl Prompt for Answer {
    fn choose_bumps(&self, _: &[Candidate]) -> Result<HashMap<String, Bump>> {
        Ok(HashMap::from([("core".to_string(), Bump::Minor)]))
    }
    fn confirm(
        &self,
        _: &otf_release_core::summary::Plan,
        _: &str,
        _: bool,
        _: &str,
        _: &str,
    ) -> Result<bool> {
        Ok(self.0)
    }
    fn confirm_post_release_cleanup(&self, _: &str) -> Result<bool> {
        Ok(false)
    }
}

struct NoForge;
impl Forge for NoForge {
    fn open_pr(&self, _: &str, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
    fn create_release(&self, _: &str, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
    fn release_exists(&self, _: &str) -> Result<bool> {
        Ok(false)
    }
}

/// Fails the `post_version` hook, the only one configured.
struct FailingHook;
impl HookRunner for FailingHook {
    fn run_hooks(&self, _: &Path, commands: &[String]) -> Result<()> {
        bail!("hook `{}` failed", commands[0])
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?} failed: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn write(path: PathBuf, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

struct Fixture {
    repo: tempfile::TempDir,
    remote: tempfile::TempDir,
    head: String,
}

impl Fixture {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        let remote = tempfile::tempdir().unwrap();
        let root = repo.path();
        write(
            root.join("package.json"),
            r#"{ "name": "root", "private": true, "workspaces": ["packages/*"] }"#,
        );
        write(
            root.join("packages/core/package.json"),
            "{\n  \"name\": \"core\",\n  \"version\": \"1.0.0\"\n}\n",
        );
        write(
            root.join("packages/core/CHANGELOG.md"),
            "# Changelog\n\n## [Unreleased]\n\n### Added\n- change\n",
        );
        git(root, &["init", "-q", "-b", "main"]);
        git(root, &["config", "user.email", "t@t"]);
        git(root, &["config", "user.name", "Test"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        git(root, &["add", "-A"]);
        git(root, &["commit", "-q", "-m", "init"]);
        git(root, &["tag", "core@1.0.0"]);
        git(remote.path(), &["init", "--bare", "-q"]);
        let url = remote.path().to_str().unwrap();
        git(root, &["remote", "add", "origin", url]);
        let head = git(root, &["rev-parse", "HEAD"]);
        Self { repo, remote, head }
    }

    fn root(&self) -> &Path {
        self.repo.path()
    }

    fn version(&self, install_ok: bool, confirm: bool, hooks: Hooks) -> Result<()> {
        let root = self.root();
        let adapter = NpmAdapter::with_runner(
            root,
            Box::new(Install {
                succeeds: install_ok,
            }),
        );
        let repo = GitRepo::new(root);
        let config = ReleaseConfig {
            hooks,
            tag_format: "{name}@{version}".to_string(),
            ..Default::default()
        };
        version::orchestrate(
            &adapter,
            &repo,
            &repo,
            &NoForge,
            &Answer(confirm),
            root,
            "2026-12-22",
            &VersionOptions::default(),
            &config,
            &FailingHook,
        )
    }

    fn git_hook(&self, name: &str) {
        let path = self.root().join(".git/hooks").join(name);
        write(path.clone(), "#!/bin/sh\necho rejected >&2\nexit 1\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[track_caller]
    fn assert_untouched_on(&self, branch: &str) {
        let root = self.root();
        assert_eq!(git(root, &["status", "--porcelain"]), "", "tree is clean");
        assert_eq!(git(root, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
        assert_eq!(git(root, &["branch", "--list", "release/*"]), "");
        assert_eq!(git(root, &["rev-parse", "HEAD"]), self.head);
        assert!(
            !root.join("package-lock.json").exists(),
            "a file the run created is gone too"
        );
    }
}

#[test]
fn a_failed_lockfile_refresh_is_undone() {
    let f = Fixture::new();
    let err = format!(
        "{:#}",
        f.version(false, true, Hooks::default()).unwrap_err()
    );
    assert!(err.contains("was undone"), "{err}");
    assert!(
        err.contains("registry unreachable"),
        "keeps the cause: {err}"
    );
    f.assert_untouched_on("main");
}

#[test]
fn a_failed_post_version_hook_is_undone() {
    let f = Fixture::new();
    let hooks = Hooks {
        post_version: vec!["make docs".into()],
        ..Default::default()
    };
    let err = format!("{:#}", f.version(true, true, hooks).unwrap_err());
    assert!(err.contains("make docs"), "{err}");
    f.assert_untouched_on("main");
}

#[cfg(unix)]
#[test]
fn a_rejected_commit_is_undone_in_place_on_a_feature_branch() {
    let f = Fixture::new();
    git(f.root(), &["checkout", "-q", "-b", "feature"]);
    f.git_hook("pre-commit");
    let err = format!("{:#}", f.version(true, true, Hooks::default()).unwrap_err());
    assert!(err.contains("rejected"), "{err}");
    f.assert_untouched_on("feature");
}

#[test]
fn cancelling_also_removes_new_files() {
    let f = Fixture::new();
    f.version(true, false, Hooks::default()).unwrap();
    f.assert_untouched_on("main");
}

#[cfg(unix)]
#[test]
fn a_failed_push_keeps_the_commit_and_says_how_to_finish() {
    let f = Fixture::new();
    f.git_hook("pre-push");
    let err = format!("{:#}", f.version(true, true, Hooks::default()).unwrap_err());
    assert!(
        err.contains("git push -u origin release/2026-12-22"),
        "{err}"
    );
    let subject = git(f.root(), &["log", "-1", "--format=%s"]);
    assert_eq!(subject, "chore(release): core@1.1.0");
    assert_eq!(git(f.remote.path(), &["branch", "--list"]), "");
}

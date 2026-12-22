//! `release trust`: set up trusted publishing for every package of the repo in one go.

use std::io::IsTerminal;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use anyhow::{bail, Context, Result};

use otf_release_adapters::command::SystemRunner;
use otf_release_adapters::npm::trust as npm;
use otf_release_adapters::trustpub::CratesIo;
use otf_release_core::adapter::Pkg;
use otf_release_core::config::{Ecosystem, ReleaseConfig};
use otf_release_core::stamp::{self, Provenance};
use otf_release_core::{ui, upgrade};

/// Registries identify a trusted workflow by its file name.
const WORKFLOW: &str = "release.yml";
const CRATES_TOKEN_ENV: &str = "CRATES_IO_TRUST_TOKEN";
const CRATES_TOKEN_URL: &str = "https://crates.io/settings/tokens/new";
/// Both registries ask bulk callers to go slowly.
const PAUSE: Duration = Duration::from_secs(1);

pub struct Options {
    pub dry_run: bool,
    pub all: bool,
    pub yes: bool,
}

/// What can be done about each package right now.
#[derive(Debug, Default, PartialEq)]
struct Plan {
    npm: Vec<String>,
    /// On npm, with nothing to publish: npm deletes a setup not used within two days.
    npm_later: Vec<String>,
    crates: Vec<String>,
    /// Not on their registry yet, where there is nothing to attach the setup to.
    first_release: Vec<String>,
}

/// What a registry holds of a package: its versions, or `None` when it does not exist.
type Lookup<'a> = &'a dyn Fn(Ecosystem, &str) -> Result<Option<Vec<String>>>;

fn plan(packages: &[(Ecosystem, Pkg)], all: bool, lookup: Lookup) -> Result<Plan> {
    let mut plan = Plan::default();
    for (ecosystem, pkg) in packages {
        let name = pkg.name.clone();
        let Some(versions) = lookup(*ecosystem, &name)? else {
            plan.first_release.push(name);
            continue;
        };
        match ecosystem {
            Ecosystem::Cargo => plan.crates.push(name),
            _ if all || !versions.contains(&pkg.version) => plan.npm.push(name),
            _ => plan.npm_later.push(name),
        }
    }
    Ok(plan)
}

pub fn run(
    root: &Path,
    mut config: ReleaseConfig,
    packages: Vec<(Ecosystem, Pkg)>,
    opts: &Options,
) -> Result<()> {
    if packages.is_empty() {
        ui::info(
            "No package here is published to npm or crates.io, so there is nothing to set up.",
        );
        return Ok(());
    }
    let repo = github_repo(root)?;
    let crates_io = CratesIo::default();
    ui::step(&format!("Looking up {} package(s)…", packages.len()));
    let plan = plan(&packages, opts.all, &|ecosystem, name| match ecosystem {
        Ecosystem::Cargo => {
            std::thread::sleep(PAUSE);
            Ok(crates_io.exists(name)?.then(Vec::new))
        }
        _ => npm::published_versions(&SystemRunner, name),
    })?;
    show(&plan, &repo);
    if opts.dry_run {
        return Ok(());
    }

    if plan.npm.is_empty() && plan.crates.is_empty() {
        ui::ok("Nothing to set up right now, so nothing was changed.");
        return Ok(());
    }

    if !opts.yes {
        if !std::io::stdin().is_terminal() {
            bail!("nothing was changed; pass `--yes` to run without a terminal");
        }
        let question = format!("Let {WORKFLOW} in {repo} publish these packages?");
        if !inquire::Confirm::new(&question)
            .with_default(true)
            .prompt()?
        {
            return Ok(());
        }
    }

    enable(root, &mut config, opts.yes)?;
    let mut failed = Vec::new();
    let mut npm_added = 0;
    if !plan.npm.is_empty() {
        npm::check_npm(&SystemRunner)?;
        ui::heading("npm");
        ui::detail(
            "npm opens the browser for 2FA; tick \"skip for the next 5 minutes\" to be asked once",
        );
        let interactive = |args: &[&str]| -> Result<bool> {
            let status = Command::new("npm").args(args).status();
            Ok(status.context("running npm")?.success())
        };
        npm_added = each(&plan.npm, &mut failed, |name| {
            npm::ensure_trusted(&SystemRunner, &interactive, name, &repo, WORKFLOW)
        });
    }
    if !plan.crates.is_empty() {
        ui::heading("crates.io");
        let token = crates_token()?;
        each(&plan.crates, &mut failed, |name| {
            crates_io.ensure_trusted(&token, name, &repo, WORKFLOW)
        });
    }

    ui::heading("Next");
    ui::detail(&format!(
        "commit `release.toml` and `{WORKFLOW}` if they changed"
    ));
    if npm_added > 0 {
        ui::detail("publish the npm packages within 2 days, or npm deletes their setup");
    }
    if !plan.npm_later.is_empty() || !plan.first_release.is_empty() {
        ui::detail("run `release trust` again when the remaining packages are being released");
    }
    if !failed.is_empty() {
        bail!(
            "{} package(s) were not set up: {}. They still publish with the token secret; fix the \
             cause above and run `release trust` again",
            failed.len(),
            failed.join(", ")
        );
    }
    Ok(())
}

fn show(plan: &Plan, repo: &str) {
    ui::heading(&format!("Trusted publishing for {repo}"));
    for (names, what) in [
        (&plan.npm, "npm: set up now"),
        (&plan.crates, "crates.io: set up now"),
        (
            &plan.npm_later,
            "npm: later. Their current version is already published, and npm deletes a setup not \
             used within 2 days. Run this after `release version`, before merging its PR",
        ),
        (
            &plan.first_release,
            "First release: needs the token secret once, then run this again",
        ),
    ] {
        if !names.is_empty() {
            ui::info(&format!("{what} ({})", names.len()));
            for name in names {
                ui::detail(name);
            }
        }
    }
}

/// Set up each package, carrying on past one that fails. Returns how many are newly set up.
fn each(
    names: &[String],
    failed: &mut Vec<String>,
    ensure: impl Fn(&str) -> Result<bool>,
) -> usize {
    let mut added = 0;
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(PAUSE);
        }
        match ensure(name) {
            Ok(true) => {
                added += 1;
                ui::ok(&format!("{name}: set up"));
            }
            Ok(false) => ui::ok(&format!("{name}: already set up")),
            Err(err) => {
                ui::warn(&format!("{name}: {err:#}"));
                failed.push(name.clone());
            }
        }
    }
    added
}

/// Turn the setting on and give the workflow the permission it needs.
fn enable(root: &Path, config: &mut ReleaseConfig, yes: bool) -> Result<()> {
    if !config.publish.trusted {
        config.publish.trusted = true;
        config.save_preserving(root)?;
        ui::ok("release.toml: `publish.trusted = true`");
    }
    let path = root.join(".github/workflows").join(WORKFLOW);
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    if current.contains("id-token: write") {
        return Ok(());
    }
    let edited = !current.is_empty() && stamp::provenance(&current) != Provenance::Generated;
    if edited && yes {
        ui::warn(&format!(
            "{WORKFLOW} was edited by hand, so it was left alone: add `id-token: write` under its \
             `permissions`, or run `release upgrade`"
        ));
        return Ok(());
    }
    // Regenerating an untouched file loses nothing; an edited one is shown and asked about.
    upgrade::orchestrate(root, &upgrade::UpgradeOptions { force: !edited })
}

fn crates_token() -> Result<String> {
    if let Some(token) = std::env::var(CRATES_TOKEN_ENV)
        .ok()
        .filter(|t| !t.is_empty())
    {
        return Ok(token);
    }
    if !std::io::stdin().is_terminal() {
        bail!("set {CRATES_TOKEN_ENV} to a crates.io token with the `trusted-publishing` scope");
    }
    ui::detail(&format!(
        "create a token with only the `trusted-publishing` scope: {CRATES_TOKEN_URL}"
    ));
    ui::detail("it is used for this run and not stored; you can revoke it afterwards");
    let token = inquire::Password::new("crates.io token:")
        .without_confirmation()
        .prompt()?;
    Ok(token.trim().to_string())
}

/// `owner/repo` of the `origin` remote.
fn github_repo(root: &Path) -> Result<String> {
    let out = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(root)
        .output()
        .context("running git")?;
    parse_github_repo(String::from_utf8_lossy(&out.stdout).trim()).context(
        "`origin` is not a github.com repository; trusted publishing is set up here only for \
         GitHub Actions",
    )
}

fn parse_github_repo(url: &str) -> Option<String> {
    let rest = url.split_once("github.com")?;
    // The host must end there: `git@github.com:o/r`, `https://user@github.com/o/r.git`.
    let boundary = rest.0.is_empty() || rest.0.ends_with(['@', '/']);
    let path = rest.1.strip_prefix([':', '/'])?.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, repo) = path.split_once('/')?;
    (boundary && !owner.is_empty() && !repo.is_empty() && !repo.contains('/'))
        .then(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_repo_from_every_remote_spelling() {
        for url in [
            "git@github.com:Org/my.repo.git",
            "https://github.com/Org/my.repo",
            "https://token@github.com/Org/my.repo.git",
            "ssh://git@github.com/Org/my.repo.git",
        ] {
            assert_eq!(
                parse_github_repo(url).as_deref(),
                Some("Org/my.repo"),
                "{url}"
            );
        }
        for url in [
            "",
            "git@gitlab.com:o/r.git",
            "https://notgithub.com/o/r",
            "https://github.com/o",
        ] {
            assert_eq!(parse_github_repo(url), None, "{url}");
        }
    }

    #[test]
    fn plans_only_what_a_registry_will_keep() {
        let pkg = |ecosystem, name: &str, version: &str| {
            let pkg = Pkg {
                name: name.into(),
                version: version.into(),
                manifest_path: Default::default(),
                changelog_path: Default::default(),
                publishable: true,
                internal_deps: Vec::new(),
            };
            (ecosystem, pkg)
        };
        let packages = [
            pkg(Ecosystem::Npm, "releasing", "1.1.0"),
            pkg(Ecosystem::Npm, "idle", "1.0.0"),
            pkg(Ecosystem::Npm, "new-js", "0.1.0"),
            pkg(Ecosystem::Cargo, "krate", "1.0.0"),
            pkg(Ecosystem::Cargo, "new-krate", "0.1.0"),
        ];
        let lookup = |_: Ecosystem, name: &str| {
            Ok((!name.starts_with("new")).then(|| vec!["1.0.0".to_string()]))
        };
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let expected = Plan {
            npm: names(&["releasing"]),
            npm_later: names(&["idle"]),
            crates: names(&["krate"]),
            first_release: names(&["new-js", "new-krate"]),
        };
        assert_eq!(plan(&packages, false, &lookup).unwrap(), expected);
        let all = plan(&packages, true, &lookup).unwrap();
        assert_eq!(all.npm, ["releasing", "idle"]);
        assert!(all.npm_later.is_empty());
    }
}

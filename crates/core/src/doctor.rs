//! The `doctor` command — a read-only audit of a repo's release setup.
//!
//! Every other command acts at one moment: `check` gates a push, `version` cuts a release,
//! `publish` ships it. The failures that hurt most are the ones none of them can see at that
//! moment — a `release.toml` that parses, generates a workflow, and runs green while quietly
//! shipping nothing. Two packages formatting to the same tag do not error: `github-release` treats
//! an existing release as already shipped and attaches no assets. An npm package with a `build`
//! script but no build step in its block publishes an empty `dist/`. A member glob that matches no
//! directory drops a package from the release entirely.
//!
//! `doctor` looks for exactly those: the setup is inspected against what the adapters actually
//! discover on disk, and every finding names what breaks and how to fix it. It writes nothing.
//!
//! Severity is about consequence, not confidence:
//!
//! - [`Severity::Error`] — a release will silently ship the wrong thing, or not ship at all.
//! - [`Severity::Warning`] — a release will work, but something is off that will bite later.
//! - [`Severity::Suggestion`] — a practice worth adopting; nothing is broken.
//! - [`Severity::Info`] — the resolved facts, so the report is readable without the config open.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::Result;

use crate::adapter::{Adapter, Pkg};
use crate::config::{Ecosystem, JobKind, PackageEntry, ReleaseConfig, SetupSteps};
use crate::init::slug;
use crate::ui;

/// How much a finding costs if ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Suggestion,
    Info,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Suggestion => "suggestion",
            Severity::Info => "info",
        }
    }
}

/// One thing `doctor` noticed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    /// Stable kebab-case identifier, so a finding can be talked about and grepped for.
    pub code: &'static str,
    /// The package it concerns, when it concerns one.
    pub package: Option<String>,
    /// What is wrong, and what it costs.
    pub message: String,
    /// The concrete edit that resolves it.
    pub fix: Option<String>,
}

impl Finding {
    fn new(severity: Severity, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            severity,
            code,
            package: None,
            message: message.into(),
            fix: None,
        }
    }

    fn about(mut self, package: impl Into<String>) -> Self {
        self.package = Some(package.into());
        self
    }

    fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }
}

/// Everything `doctor` found, worst first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub findings: Vec<Finding>,
}

impl Report {
    fn sort(&mut self) {
        self.findings.sort_by(|a, b| {
            a.severity
                .cmp(&b.severity)
                .then_with(|| a.code.cmp(b.code))
                .then_with(|| a.package.cmp(&b.package))
        });
    }

    /// A release built from this setup will misbehave.
    pub fn has_errors(&self) -> bool {
        self.findings.iter().any(|f| f.severity == Severity::Error)
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == severity)
            .count()
    }
}

/// A package as `doctor` sees it: what an adapter discovered, plus the ecosystem that found it.
#[derive(Debug, Clone)]
pub struct Discovered {
    pub ecosystem: Ecosystem,
    pub pkg: Pkg,
    /// The build command the adapter would run, when it detects one (npm's `scripts.build`).
    pub build_command: Option<String>,
}

/// Discover through every enabled adapter, then audit.
pub fn run(
    adapters: &[(Ecosystem, &dyn Adapter)],
    root: &Path,
    config: &ReleaseConfig,
) -> Result<Report> {
    let mut discovered = Vec::new();
    for (ecosystem, adapter) in adapters {
        for pkg in adapter.discover_packages()? {
            let build_command = adapter.build_command(&pkg)?;
            discovered.push(Discovered {
                ecosystem: *ecosystem,
                pkg,
                build_command,
            });
        }
    }
    let mut report = audit(config, &discovered, root);
    if let Ok(text) = std::fs::read_to_string(root.join(crate::config::CONFIG_FILE)) {
        unknown_settings(&text, &mut report.findings);
        report.sort();
    }
    Ok(report)
}

/// The whole audit as a pure function of the config, what was discovered, and the files on disk.
pub fn audit(config: &ReleaseConfig, discovered: &[Discovered], root: &Path) -> Report {
    let mut findings = Vec::new();

    // Packages this repo actually releases: discovered, publishable, not deliberately skipped.
    let released: Vec<&Discovered> = discovered
        .iter()
        .filter(|d| d.pkg.publishable && !config.skip_publish.contains(&d.pkg.name))
        .collect();

    tag_collisions(config, &released, root, &mut findings);
    missing_workflow(root, &released, &mut findings);
    stale_workflow(config, root, &mut findings);
    hand_edited_workflow(root, &mut findings);
    setup_actions(config, root, &mut findings);
    outdated_actions(config, root, &mut findings);
    setup_targets(config, &mut findings);
    missing_blocks(config, &released, root, &mut findings);
    stale_blocks(config, discovered, &mut findings);
    unbuilt_publishes(config, &released, root, &mut findings);
    empty_discovery_globs(config, discovered, root, &mut findings);
    changelog_files(config, &released, root, &mut findings);
    matrix_targets(config, &mut findings);
    tool_pin(config, &mut findings);
    supply_chain(config, &released, root, &mut findings);
    registry_login(config, &released, root, &mut findings);
    placeholder_releases(config, &released, root, &mut findings);
    facts(config, &released, &mut findings);

    let mut report = Report { findings };
    report.sort();
    report
}

/// Packages that move as one: a single version and a single changelog between them.
fn is_lockstep(config: &ReleaseConfig, root: &Path, group: &[&Discovered]) -> bool {
    let layout = config.changelog_layout();
    let versions: HashSet<&str> = group.iter().map(|d| d.pkg.version.as_str()).collect();
    let changelogs: HashSet<_> = group
        .iter()
        .map(|d| changelog_path(&layout, root, d))
        .collect();
    versions.len() == 1 && changelogs.len() == 1
}

/// A key `release.toml` sets that nothing reads. Loading skips it without a word, so a misspelled
/// `attest` or `changelog_strategy` leaves the default in force and looks configured.
fn unknown_settings(text: &str, out: &mut Vec<Finding>) {
    let keys = crate::config::ReleaseConfig::unknown_keys(text).unwrap_or_default();
    if keys.is_empty() {
        return;
    }
    out.push(
        Finding::new(
            Severity::Warning,
            "unknown-setting",
            format!(
                "`release.toml` sets {} key(s) that `release` does not read, so they have no \
                 effect: {}.",
                keys.len(),
                keys.iter()
                    .map(|k| format!("`{k}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
        .fix(
            "check the spelling against docs/configuration.md, or remove the key; if it is newer \
             than this binary, run `release self-update`",
        ),
    );
}

/// Merging a release PR ships nothing unless something then runs `publish` or `github-release`.
/// Any workflow counts, not only the generated `release.yml`.
fn missing_workflow(root: &Path, released: &[&Discovered], out: &mut Vec<Finding>) {
    if released.is_empty() {
        return;
    }
    let releases = std::fs::read_dir(root.join(".github/workflows"))
        .into_iter()
        .flatten()
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok())
        .any(|text| text.contains("release publish") || text.contains("release github-release"));
    if !releases {
        out.push(
            Finding::new(
                Severity::Warning,
                "missing-workflow",
                "no workflow in `.github/workflows` runs `release publish` or \
                 `release github-release`, so merging a release PR publishes nothing.",
            )
            .fix(
                "run `release upgrade` to generate `release.yml`, unless something outside this \
                 repo publishes it",
            ),
        );
    }
}

/// The generated workflow is written from `release.toml`, and adding a `[[package]]` does not
/// touch it. A package configured after the last `upgrade` therefore has no jobs: it is versioned
/// and tagged like any other, then builds nothing and attaches nothing to its release.
///
/// Every job name is derived from the package's slug, so their absence is checkable without
/// parsing YAML — and the fix is one command.
fn stale_workflow(config: &ReleaseConfig, root: &Path, out: &mut Vec<Finding>) {
    let path = root.join(".github/workflows/release.yml");
    let Ok(workflow) = std::fs::read_to_string(&path) else {
        // No workflow at all is a different problem, and `init` is the answer to it.
        return;
    };

    let mut missing: Vec<String> = Vec::new();
    for entry in &config.packages {
        let job = match () {
            _ if entry.is_build_only() => format!("github-release-{}", slug(&entry.name)),
            // An inline-build package has no `build-` job by design: the generator builds it inside
            // its own publish job. Expecting one here reported every freshly generated npm
            // workflow as stale — a clean `init` failing its own check.
            _ if entry.builds_inline() => format!("publish-{}", slug(&entry.name)),
            _ if !entry.command.trim().is_empty() => format!("build-{}", slug(&entry.name)),
            // A block with no build rides the catch-all publish job and needs no job of its own.
            _ => continue,
        };
        if !workflow.contains(&format!("  {job}:")) {
            missing.push(format!("{} (expected `{job}`)", entry.name));
        }
    }

    if !missing.is_empty() {
        out.push(
            Finding::new(
                Severity::Error,
                "stale-workflow",
                format!(
                    "`.github/workflows/release.yml` has no job for {} package(s): {}. They will \
                     be versioned and tagged, then build nothing and attach nothing to their \
                     release — the workflow is generated from release.toml and does not update \
                     itself when a package is added.",
                    missing.len(),
                    missing.join(", ")
                ),
            )
            .fix("run `release upgrade --force` and commit the regenerated workflow"),
        );
    }
}

/// A generated workflow changed since it was generated. The next `upgrade` overwrites it, so a
/// hand edit — usually a workaround for something release.toml cannot yet say — is only ever
/// temporary, and it is better found now than after it has been dropped.
fn hand_edited_workflow(root: &Path, out: &mut Vec<Finding>) {
    let Ok(workflow) = std::fs::read_to_string(root.join(".github/workflows/release.yml")) else {
        return;
    };
    if crate::stamp::provenance(&workflow) == crate::stamp::Provenance::Edited {
        out.push(
            Finding::new(
                Severity::Warning,
                "workflow-hand-edited",
                "`.github/workflows/release.yml` was edited by hand since it was generated. The \
                 next `release upgrade` regenerates it from release.toml and discards the edit.",
            )
            .fix(
                "express the change in release.toml (`env`, `[[package.setup]]`, …) and run \
                 `release upgrade`; it lists the edited lines before overwriting them",
            ),
        );
    }
}

/// A workflow pinning one of the actions `release` generates to an older major than it now emits.
///
/// Most such pins still run, so they are suggestions — with one exception. `actions/checkout`
/// before v6 always initialises its clone as SHA-1, and in a SHA-256 repository every job then
/// fails at the first step with `fatal: mismatched algorithms: client sha1; server sha256`. That
/// is an error, reported separately so it is not lost among the suggestions.
///
/// Every workflow is scanned, not only `release.yml`: a CI workflow written by hand fails the same
/// way, and it is the one `upgrade` will never fix.
fn outdated_actions(config: &ReleaseConfig, root: &Path, out: &mut Vec<Finding>) {
    let sha256 = crate::git::object_format(root).as_deref() == Some("sha256");
    // A `[[setup]]` step's `uses` is copied verbatim into the generated workflow, so an old pin
    // written there survives `upgrade`: its fix is in release.toml.
    let configured: Vec<&str> = std::iter::once(&config.setup)
        .chain(config.packages.iter().filter_map(|p| p.setup.as_ref()))
        .flat_map(|setup| setup.steps())
        .filter_map(|step| step.uses.as_deref())
        .collect();
    outdated_actions_in(root, sha256, &configured, out);
}

fn outdated_actions_in(root: &Path, sha256: bool, configured: &[&str], out: &mut Vec<Finding>) {
    let dir = root.join(".github/workflows");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("yml" | "yaml")))
        .collect();
    files.sort();

    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let name = rel(root, &path);
        // A stamped workflow is the generator's, and regenerating it is the whole fix.
        let fix_by_upgrade = crate::stamp::provenance(&text) != crate::stamp::Provenance::Unstamped;

        let mut old_checkout: Vec<String> = Vec::new();
        let mut outdated: Vec<String> = Vec::new();
        let mut from_config: Vec<String> = Vec::new();
        for uses in text.lines().filter_map(uses_value) {
            let Some((repo, major)) = crate::actions::parse_pin(uses) else {
                continue;
            };
            let current = crate::actions::ALL
                .iter()
                .find(|a| a.repo == repo)
                .map(|a| a.major);
            let Some(current) = current else {
                continue;
            };
            if major >= current {
                continue;
            }
            let line = format!("`{uses}` (now `@v{current}`)");
            let list = if repo == crate::actions::CHECKOUT.repo
                && major < crate::actions::CHECKOUT_SHA256_FROM
                && sha256
            {
                &mut old_checkout
            } else {
                &mut outdated
            };
            if configured.contains(&uses) && !from_config.contains(&line) {
                from_config.push(line.clone());
            }
            if !list.contains(&line) {
                list.push(line);
            }
        }

        let fix = |pins: &[String]| {
            let in_config: Vec<&str> = pins
                .iter()
                .filter(|p| from_config.contains(p))
                .map(String::as_str)
                .collect();
            if fix_by_upgrade && !in_config.is_empty() {
                format!(
                    "in release.toml, change {}; then run `release upgrade` and commit the \
                     regenerated workflow",
                    in_config.join(", ")
                )
            } else if fix_by_upgrade {
                "run `release upgrade` and commit the regenerated workflow".to_string()
            } else {
                format!("in `{name}`, change {}", pins.join(", "))
            }
        };

        if !old_checkout.is_empty() {
            out.push(
                Finding::new(
                    Severity::Error,
                    "checkout-sha256",
                    format!(
                        "`{name}` checks out with {}, which clones as SHA-1. This repository uses \
                         SHA-256 object IDs, so every job fails at its first step with `fatal: \
                         mismatched algorithms: client sha1; server sha256`. actions/checkout \
                         supports SHA-256 from v6.0.3.",
                        old_checkout.join(", ")
                    ),
                )
                .fix(fix(&old_checkout)),
            );
        }
        if !outdated.is_empty() {
            out.push(
                Finding::new(
                    Severity::Suggestion,
                    "outdated-action",
                    format!(
                        "`{name}` pins {} — older than what `release` generates. These still run, \
                         but miss runtime and security updates; actions/checkout before v6 also \
                         cannot clone a SHA-256 repository.",
                        outdated.join(", ")
                    ),
                )
                .fix(fix(&outdated)),
            );
        }
    }
}

/// The value of a `uses:` key on a workflow line — `- uses: x@v1`, `uses: "x@v1"  # pin` — or
/// `None` for any other line.
fn uses_value(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let line = line.strip_prefix("- ").unwrap_or(line).trim_start();
    let value = line.strip_prefix("uses:")?;
    let value = value.split(" #").next().unwrap_or(value).trim();
    let value = value.trim_matches(|c| c == '"' || c == '\'');
    (!value.is_empty()).then_some(value)
}

/// A `setup` step pointing at a local composite action that is not in the repo.
///
/// GitHub resolves `uses: ./path` against the checkout, and a path that is not there fails the job
/// at startup with "Can't find 'action.yml'" — before the build, before anything that would say
/// which package was misconfigured. The path is in `release.toml` and the action is on disk, so the
/// mismatch is visible here, long before a release run.
fn setup_actions(config: &ReleaseConfig, root: &Path, out: &mut Vec<Finding>) {
    // One finding per distinct path: the repo-wide list is shared by most packages, and
    // reporting it once per package would bury everything else.
    let mut seen: Vec<&str> = Vec::new();
    let referenced = std::iter::once(&config.setup)
        .chain(config.packages.iter().filter_map(|p| p.setup.as_ref()))
        .flat_map(|setup| setup.steps())
        .filter_map(|step| step.uses.as_deref())
        // Only a local action is checkable; a published `owner/repo@v1` is resolved by GitHub.
        .filter(|uses| uses.starts_with("./"));

    for uses in referenced {
        if seen.contains(&uses) {
            continue;
        }
        seen.push(uses);
        let dir = root.join(uses.trim_start_matches("./"));
        if dir.join("action.yml").is_file() || dir.join("action.yaml").is_file() {
            continue;
        }
        out.push(
            Finding::new(
                Severity::Error,
                "setup-action-missing",
                format!(
                "`setup.uses` points at `{uses}`, which has no `action.yml` in this repo. Every \
                     job that runs it fails at startup, before doing any work."
                ),
            )
            .fix(format!(
                "create `{uses}/action.yml`, correct the path in release.toml, or replace \
                 `uses` with `run` commands"
            )),
        );
    }
}

/// A `targets` filter that names a triple the package never builds, or that leaves a step with no
/// job to run in at all.
///
/// Both are silent in CI. A misspelled triple simply never matches `matrix.triple`, so the step is
/// skipped on every row and the build fails later at the command that needed the tool; a filter on
/// a package with no matrix means the step is not emitted anywhere, with nothing in the generated
/// YAML to show that it was asked for.
fn setup_targets(config: &ReleaseConfig, out: &mut Vec<Finding>) {
    // Repo-wide steps reach every package that has not replaced the list, so their triples are
    // checked against the union of what those packages build.
    let inheriting: Vec<&PackageEntry> = config
        .packages
        .iter()
        .filter(|pkg| pkg.setup.is_none())
        .collect();
    check_setup_targets(&config.setup, &inheriting, "[[setup]]", out);

    for pkg in &config.packages {
        if let Some(setup) = &pkg.setup {
            let context = format!("package `{}`: [[package.setup]]", pkg.name);
            check_setup_targets(setup, std::slice::from_ref(&pkg), &context, out);
        }
    }
}

fn check_setup_targets(
    setup: &SetupSteps,
    scope: &[&PackageEntry],
    context: &str,
    out: &mut Vec<Finding>,
) {
    let known: Vec<&str> = scope
        .iter()
        .filter(|pkg| pkg.matrix)
        .flat_map(|pkg| pkg.targets.iter())
        .map(|target| target.triple.as_str())
        .collect();

    for step in setup.emitting() {
        // With no `targets`, the step reaches every job its `jobs` allows; only a build job has a
        // matrix. A `matrix.*` expression anywhere else evaluates to an empty string, silently —
        // a cache keyed on `matrix.triple` then shares one key across unrelated jobs.
        if step.targets.is_empty() && step.reads_matrix() && step.jobs != [JobKind::Build] {
            let label = step
                .uses
                .clone()
                .unwrap_or_else(|| "the script step".to_string());
            out.push(
                Finding::new(
                    Severity::Warning,
                    "setup-matrix-outside-build",
                    format!(
                        "{context}: `{label}` reads `matrix.*`, but it also runs in jobs that have \
                         no matrix, where the expression is an empty string."
                    ),
                )
                .fix("add `jobs = [\"build\"]` to the step"),
            );
        }
    }

    for step in setup.emitting().filter(|step| !step.targets.is_empty()) {
        let label = step
            .uses
            .clone()
            .unwrap_or_else(|| "the script step".to_string());

        if known.is_empty() {
            out.push(
                Finding::new(
                    Severity::Warning,
                    "setup-targets-never-runs",
                    format!(
                        "{context}: `{label}` is filtered to specific targets, but no package it \
                         applies to builds a matrix. A `targets` filter selects matrix rows, so \
                         this step is emitted in no job at all."
                    ),
                )
                .fix(
                    "drop `targets` so the step runs in every job, or move it to the \
                      `[[package.setup]]` of a matrix package"
                        .to_string(),
                ),
            );
            continue;
        }

        let unknown: Vec<&str> = step
            .targets
            .iter()
            .map(String::as_str)
            .filter(|triple| !known.contains(triple))
            .collect();
        if !unknown.is_empty() {
            out.push(
                Finding::new(
                    Severity::Warning,
                    "setup-targets-unknown",
                    format!(
                        "{context}: `{label}` is filtered to `{}`, which no package it applies to \
                         builds. A triple that never matches silently skips the step on every row.",
                        unknown.join("`, `")
                    ),
                )
                .fix(format!(
                    "use one of the declared triples: {}",
                    known.join(", ")
                )),
            );
        }

        if step
            .targets
            .iter()
            .all(|triple| known.contains(&triple.as_str()))
            && known
                .iter()
                .all(|triple| step.targets.iter().any(|t| t == triple))
        {
            // Listing every triple does select every *row* — but it also keeps the step out of
            // every job with no matrix. For a step that reads `matrix.*` that second effect is the
            // point, and "drop it" would move the step into jobs where the expression is empty.
            let finding = if step.reads_matrix() && step.jobs.is_empty() {
                Finding::new(
                    Severity::Suggestion,
                    "setup-targets-redundant",
                    format!(
                        "{context}: `{label}` lists every target the packages it applies to build. \
                         It selects no rows, but it is what keeps this step — which reads \
                         `matrix.*` — out of jobs that have no matrix."
                    ),
                )
                .fix("replace `targets` with `jobs = [\"build\"]`, which says that directly")
            } else {
                Finding::new(
                    Severity::Suggestion,
                    "setup-targets-redundant",
                    format!(
                        "{context}: `{label}` lists every target the packages it applies to build, \
                         so the filter selects nothing."
                    ),
                )
                .fix("drop `targets` — the step already runs on every row")
            };
            out.push(finding);
        }
    }
}

/// Two packages that format to the same tag is the quietest failure this tool has: nothing errors,
/// and the second package's GitHub Release is skipped as "already shipped" with no assets attached.
///
/// The one exception is a lockstep group of registry packages: same version, one changelog, and
/// `mode = "publish"` (which a package with no block defaults to). Sharing a tag is then the
/// intent — one tag and one GitHub Release for the whole group — and `publish` handles it, writing
/// the tag once the last of them is out. A `build-only` member still collides, because its assets
/// need a release of its own, and so does a generic one: its tag is the only record that it shipped.
fn tag_collisions(
    config: &ReleaseConfig,
    released: &[&Discovered],
    root: &Path,
    out: &mut Vec<Finding>,
) {
    let tags = config.tag_formats();
    let one_release = |names: &[&str]| {
        let group: Vec<&Discovered> = released
            .iter()
            .copied()
            .filter(|d| names.contains(&d.pkg.name.as_str()))
            .collect();
        let registry_only = group.iter().all(|d| {
            d.ecosystem != Ecosystem::Generic
                && config
                    .package(&d.pkg.name)
                    .is_none_or(|e| e.mode == crate::config::Mode::Publish)
        });
        registry_only && is_lockstep(config, root, &group)
    };

    // Same *format* without `{name}`: latent, and independent of what the versions happen to be
    // today. Two packages sharing such a format collide the moment their versions meet.
    let mut by_format: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for d in released {
        by_format
            .entry(tags.for_package(&d.pkg.name))
            .or_default()
            .push(d.pkg.name.as_str());
    }
    for (format, mut names) in by_format {
        if format.contains("{name}") || names.len() < 2 || one_release(&names) {
            continue;
        }
        names.sort();
        out.push(
            Finding::new(
                Severity::Error,
                "tag-collision",
                format!(
                    "{} packages share the tag format `{format}`, which has no `{{name}}`: {}. \
                     They format to the same tag whenever their versions match, and the second \
                     one then gets no GitHub Release of its own, with no error: its notes and \
                     any build-only assets are never attached.",
                    names.len(),
                    names.join(", ")
                ),
            )
            .fix(
                "give all but one of them a scoped `tag_format = \"{name}@{version}\"` in its \
                 `[[package]]` block, or change the repo-wide `tag_format` to include `{name}`",
            ),
        );
    }

    // Same *tag string* right now: already broken, not merely latent.
    let mut by_tag: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for d in released {
        if let Ok(tag) = tags.tag_for(&d.pkg.name, &d.pkg.version) {
            by_tag.entry(tag).or_default().push(d.pkg.name.as_str());
        }
    }
    for (tag, mut names) in by_tag {
        if names.len() < 2 || one_release(&names) {
            continue;
        }
        names.sort();
        out.push(
            Finding::new(
                Severity::Error,
                "tag-collision-now",
                format!(
                    "{} packages resolve to the tag `{tag}` at their current versions: {}. \
                     The tag gets one GitHub Release, made by whichever reaches it first; the \
                     others get none.",
                    names.len(),
                    names.join(", ")
                ),
            )
            .fix("scope `tag_format` per package so each one owns its own tag line"),
        );
    }
}

/// A package `release version` has never cut: still at the `0.0.0` sentinel, or with no version
/// section in its changelog. `publish` holds such a package back, so a gap in its setup cannot ship
/// anything yet and is only worth a reminder. An unreadable changelog counts as released, which
/// keeps the stricter finding.
fn never_released(config: &ReleaseConfig, root: &Path, d: &Discovered) -> bool {
    d.pkg.version == crate::check::UNRELEASED_VERSION
        || !crate::changelog::has_any_release_section(&changelog_path(
            &config.changelog_layout(),
            root,
            d,
        ))
        .unwrap_or(true)
}

/// A release cut as `0.0.0`. Its notes sit under a version `publish` refuses, and no longer under
/// `[Unreleased]`, so `version` does not offer the package either: it is stuck.
fn placeholder_releases(
    config: &ReleaseConfig,
    released: &[&Discovered],
    root: &Path,
    out: &mut Vec<Finding>,
) {
    let placeholder = crate::check::UNRELEASED_VERSION;
    let layout = config.changelog_layout();
    for d in released.iter().filter(|d| d.pkg.version == placeholder) {
        let changelog = changelog_path(&layout, root, d);
        if crate::changelog::has_release_section(&changelog, placeholder).unwrap_or(false) {
            out.push(
                Finding::new(
                    Severity::Error,
                    "placeholder-release",
                    format!(
                        "`{}` was cut as {placeholder}, which means \"no version chosen yet\" and \
                         is never published.",
                        d.pkg.name
                    ),
                )
                .about(&d.pkg.name)
                .fix(format!(
                    "in {}, move the notes under `## [{placeholder}]` back to `## [Unreleased]` \
                     and delete that heading; then run `release version` and pick Major, Minor or \
                     Patch",
                    rel(root, &changelog)
                )),
            );
        }
    }
}

/// A released package with no block cannot be configured. What that costs depends on the package:
/// one with a build script is published without being built, and one whose ecosystem has no publish
/// job is not published at all. Anything else ships from the shared publish job as it is.
fn missing_blocks(
    config: &ReleaseConfig,
    released: &[&Discovered],
    root: &Path,
    out: &mut Vec<Finding>,
) {
    for d in released {
        if config.package(&d.pkg.name).is_some() {
            continue;
        }
        // Mirrors the generated workflow: the shared publish job covers npm whenever it is enabled,
        // and any other ecosystem once one of its packages is configured to publish.
        let has_publish_job = d.ecosystem == Ecosystem::Npm
            || config
                .packages
                .iter()
                .any(|e| e.adapter == d.ecosystem && e.is_publish());
        let (severity, cost) = if d.build_command.is_some() && !builds_on_publish(root, d) {
            (
                Severity::Error,
                "It declares a build script, and with no block to run it the package is published \
                 without being built.",
            )
        } else if !has_publish_job {
            (
                Severity::Error,
                "No package of its ecosystem is configured to publish, so the generated workflow \
                 has no job that would publish it.",
            )
        } else {
            (
                Severity::Suggestion,
                "It still publishes, with the repo-wide settings; a block is where its own build, \
                 tag format or changelog would go.",
            )
        };
        let (severity, message) = if severity == Severity::Error && never_released(config, root, d)
        {
            (
                Severity::Suggestion,
                format!(
                    "`{}` has not been released yet and has no `[[package]]` block. Add one before \
                     its first release. {cost}",
                    d.pkg.name
                ),
            )
        } else {
            (
                severity,
                format!(
                    "`{}` is set to publish but has no `[[package]]` block. {cost}",
                    d.pkg.name
                ),
            )
        };
        out.push(
            Finding::new(severity, "missing-package-block", message)
            .about(&d.pkg.name)
            .fix("run `release config` → Ecosystems and confirm, which writes the missing blocks"),
        );
    }
}

/// A block for a package no adapter finds generates jobs that release nothing.
fn stale_blocks(config: &ReleaseConfig, discovered: &[Discovered], out: &mut Vec<Finding>) {
    let known: HashSet<&str> = discovered.iter().map(|d| d.pkg.name.as_str()).collect();
    for entry in &config.packages {
        // Generic packages are declared by hand; no adapter discovers them.
        if entry.adapter == Ecosystem::Generic || known.contains(entry.name.as_str()) {
            continue;
        }
        let reason = if config.adapters.contains(&entry.adapter) {
            "no enabled adapter discovers it"
        } else {
            "its ecosystem is not enabled"
        };
        out.push(
            Finding::new(
                Severity::Error,
                "stale-package-block",
                format!(
                    "`{}` has a `[[package]]` block but {reason}, so its generated jobs release \
                     nothing.",
                    entry.name
                ),
            )
            .about(&entry.name)
            .fix("remove the block, or fix `[discovery]` / `adapters` so the package is found"),
        );
    }
}

/// How the workflow logs in to npm and crates.io.
fn registry_login(
    config: &ReleaseConfig,
    released: &[&Discovered],
    root: &Path,
    out: &mut Vec<Finding>,
) {
    let to_registry: Vec<&Discovered> = released
        .iter()
        .copied()
        .filter(|d| {
            config
                .package(&d.pkg.name)
                .is_none_or(|entry| entry.is_publish())
        })
        .collect();
    let has = |eco: Ecosystem| to_registry.iter().any(|d| d.ecosystem == eco);
    let (npm, cargo) = (has(Ecosystem::Npm), has(Ecosystem::Cargo));

    let names = |eco: Ecosystem| {
        let mut names: Vec<&str> = to_registry
            .iter()
            .filter(|d| d.ecosystem == eco)
            .map(|d| d.pkg.name.as_str())
            .collect();
        names.sort_unstable();
        names.join(", ")
    };
    let mut packages = Vec::new();
    if npm {
        packages.push(format!("npm: {}", names(Ecosystem::Npm)));
    }
    if cargo {
        packages.push(format!("crates.io: {}", names(Ecosystem::Cargo)));
    }
    let packages = packages.join("; ");

    if !config.publish.trusted && (npm || cargo) {
        let count = to_registry
            .iter()
            .filter(|d| matches!(d.ecosystem, Ecosystem::Npm | Ecosystem::Cargo))
            .count();
        let deadline = if npm {
            " npm plans to end direct publishing with tokens that bypass 2FA on 2027-02-28."
        } else {
            ""
        };
        out.push(
            Finding::new(
                Severity::Suggestion,
                "token-publishing",
                format!(
                    "{count} package(s) are published with a stored token ({packages}).{deadline} \
                     Trusted publishing needs no token."
                ),
            )
            .fix(
                "run `release trust` after `release version`, before merging its PR: it sets up \
                 all of them (`--dry-run` shows the plan)",
            ),
        );
    }
    if config.publish.trusted && (npm || cargo) {
        // `doctor` asks no registry, so it can say what should be set up, not what is.
        out.push(Finding::new(
            Severity::Info,
            "trusted-publishing",
            format!(
                "published without a token where the registry trusts this workflow, else with the \
                 secret ({packages}). `release trust` sets up any that are missing."
            ),
        ));
    }

    let workflow = std::fs::read_to_string(root.join(".github/workflows/release.yml"));
    if config.publish.trusted
        && (npm || cargo)
        && workflow.is_ok_and(|text| !text.contains("id-token: write"))
    {
        out.push(
            Finding::new(
                Severity::Warning,
                "trusted-publishing-inactive",
                "`publish.trusted` is on, but `release.yml` does not grant `id-token: write`, so \
                 publishing still uses the stored tokens.",
            )
            .fix("run `release trust`, or `release upgrade`, and commit the regenerated workflow"),
        );
    }

    // npm signs provenance for a trusted publish from a public repo by itself, and rejects the
    // package when `repository` does not name the repo it was built in.
    for d in &to_registry {
        let signs = config.publish.trusted
            || config
                .package(&d.pkg.name)
                .is_some_and(|entry| entry.provenance);
        if d.ecosystem != Ecosystem::Npm || !signs {
            continue;
        }
        let names_repo = std::fs::read_to_string(root.join(&d.pkg.manifest_path))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .is_none_or(|manifest| !manifest["repository"].is_null());
        if !names_repo {
            out.push(
                Finding::new(
                    Severity::Warning,
                    "missing-repository",
                    format!(
                        "`{}` has no `repository` in its package.json. npm checks it against the \
                         repository that built the package when it publishes with provenance, which \
                         trusted publishing from a public repo always does, and rejects a mismatch.",
                        d.pkg.name
                    ),
                )
                .about(&d.pkg.name)
                .fix("add `\"repository\": \"github:<owner>/<repo>\"`"),
            );
        }
    }
}

/// Whether `npm publish` builds the package itself, through a lifecycle hook that runs its `build`
/// script. A hook that does something else (`husky`, a lint) does not count.
fn builds_on_publish(root: &Path, d: &Discovered) -> bool {
    if d.ecosystem != Ecosystem::Npm {
        return false;
    }
    let Some(manifest) = std::fs::read_to_string(root.join(&d.pkg.manifest_path))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
    else {
        return false;
    };
    let script = |name: &str| manifest["scripts"][name].as_str().unwrap_or_default();
    let build = script("build").trim();
    ["prepublishOnly", "prepack", "prepare"].iter().any(|hook| {
        script(hook).split(['&', ';', '|']).map(str::trim).any(|c| {
            let words: Vec<&str> = c.split_whitespace().collect();
            (!build.is_empty() && c == build)
                || matches!(
                    words.as_slice(),
                    ["npm" | "pnpm" | "yarn" | "bun", "run", "build", ..]
                        | ["pnpm" | "yarn", "build", ..]
                )
        })
    })
}

/// The npm trap: a package whose manifest declares a build, configured with none. `npm publish`
/// then packs whatever is on disk — for a package whose `files` points at `dist/`, nothing.
fn unbuilt_publishes(
    config: &ReleaseConfig,
    released: &[&Discovered],
    root: &Path,
    out: &mut Vec<Finding>,
) {
    // Packages that publish straight from source: no build script was detected and no block
    // configures one. Usually deliberate (a crate, a JSR module, plain JS), so it is a fact, not a
    // fault — but a package expected to ship compiled output shows up here first.
    let mut unbuilt: Vec<&str> = released
        .iter()
        .filter(|d| d.build_command.is_none())
        .filter(|d| match config.package(&d.pkg.name) {
            Some(entry) => !entry.is_build_only() && entry.command.trim().is_empty(),
            None => true,
        })
        .map(|d| d.pkg.name.as_str())
        .collect();
    unbuilt.sort();
    unbuilt.dedup();
    if !unbuilt.is_empty() {
        out.push(Finding::new(
            Severity::Info,
            "publish-without-build",
            format!(
                "{} package(s) publish as-is, with no build step: {}.",
                unbuilt.len(),
                unbuilt.join(", ")
            ),
        ));
    }

    for d in released {
        let Some(command) = &d.build_command else {
            continue;
        };
        let Some(entry) = config.package(&d.pkg.name) else {
            continue; // already reported as a missing block
        };
        if !entry.command.trim().is_empty() || builds_on_publish(root, d) {
            continue;
        }
        let (severity, when) = if never_released(config, root, d) {
            (
                Severity::Suggestion,
                "its first release would be published without being built",
            )
        } else {
            (Severity::Error, "it is published without ever being built")
        };
        out.push(
            Finding::new(
                severity,
                "unbuilt-publish",
                format!(
                    "`{}` declares a build script but its block configures no build command, so \
                     {when}.",
                    d.pkg.name
                ),
            )
            .about(&d.pkg.name)
            .fix(format!(
                "set `command = \"{command}\"` in its `[[package]]` block"
            )),
        );
    }
}

/// A declared member directory that matches nothing drops a package silently: `[discovery]` is the
/// member set, and a glob matching nothing is not an error anywhere else.
fn empty_discovery_globs(
    config: &ReleaseConfig,
    discovered: &[Discovered],
    root: &Path,
    out: &mut Vec<Finding>,
) {
    // Resolved on disk, so `./packages/a/` and `packages/a` are the same place.
    let resolve = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let found: HashSet<_> = discovered
        .iter()
        .filter(|d| d.ecosystem == Ecosystem::Npm)
        .map(|d| resolve(&root.join(&d.pkg.manifest_path)))
        .collect();
    for pattern in &config.discovery.npm {
        // An exclusion names what to leave out; matching no package is its job.
        if pattern.starts_with('!') {
            continue;
        }
        let manifests = root.join(pattern).join("package.json");
        let matched = glob::glob(&manifests.to_string_lossy())
            .into_iter()
            .flatten()
            .flatten()
            .any(|manifest| found.contains(&resolve(&manifest)));
        if !matched {
            out.push(
                Finding::new(
                    Severity::Error,
                    "discovery-matches-nothing",
                    format!(
                        "`[discovery] npm` lists `{pattern}`, which matches no package. Since the \
                         list *is* the member set, anything it was meant to name is not released \
                         at all — and a glob matching nothing raises no error anywhere else."
                    ),
                )
                .fix("correct the path, or drop the entry if the package moved"),
            );
        }
    }
}

/// The changelog a package's notes go to. In package scope the layout defers to the adapter, whose
/// path is absolute in a real run; a relative one resolves against the root so both shapes name the
/// same file.
fn changelog_path(
    layout: &crate::config::ChangelogLayout,
    root: &Path,
    d: &Discovered,
) -> std::path::PathBuf {
    layout.path_for(root, &d.pkg.name).unwrap_or_else(|| {
        if d.pkg.changelog_path.is_absolute() {
            d.pkg.changelog_path.clone()
        } else {
            root.join(&d.pkg.changelog_path)
        }
    })
}

/// Curated notes are the source of truth for what ships, so a released package whose changelog file
/// does not exist can never be released: its `[Unreleased]` is empty by definition.
fn changelog_files(
    config: &ReleaseConfig,
    released: &[&Discovered],
    root: &Path,
    out: &mut Vec<Finding>,
) {
    if config.changelog_strategy != crate::config::ChangelogStrategy::Curated {
        return;
    }
    let layout = config.changelog_layout();
    let mut sharing: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    // Collected, not reported one by one: the explanation is identical for every package, so N
    // packages produced N copies of the same paragraph.
    let mut missing: Vec<String> = Vec::new();

    for d in released {
        let path = changelog_path(&layout, root, d);
        if !path.exists() {
            missing.push(format!("{} ({})", d.pkg.name, rel(root, &path)));
        }
        sharing
            .entry(rel(root, &path))
            .or_default()
            .push(d.pkg.name.as_str());
    }

    if !missing.is_empty() {
        missing.sort();
        out.push(
            Finding::new(
                Severity::Warning,
                "missing-changelog",
                format!(
                    "{} package(s) have no changelog: {}. With the curated strategy a package with \
                     no `[Unreleased]` notes is never offered for release.",
                    missing.len(),
                    missing.join(", ")
                ),
            )
            .fix("create each file with a `## [Unreleased]` heading"),
        );
    }

    // Sharing one changelog is correct for a lockstep group and wrong for packages that version
    // independently — their notes end up interleaved in one file under one version heading.
    for (path, mut names) in sharing {
        if names.len() < 2 {
            continue;
        }
        names.sort();
        let versions: HashSet<&str> = released
            .iter()
            .filter(|d| names.contains(&d.pkg.name.as_str()))
            .map(|d| d.pkg.version.as_str())
            .collect();
        if versions.len() < 2 {
            continue; // one version across all of them: a lockstep group, which is the point
        }
        out.push(
            Finding::new(
                Severity::Warning,
                "shared-changelog",
                format!(
                    "{} packages at {} different versions all write release notes into `{path}`: \
                     {}. Independently versioned packages interleave their notes under one \
                     heading.",
                    names.len(),
                    versions.len(),
                    names.join(", ")
                ),
            )
            .fix(
                "set `changelog_scope = \"package\"`, or name a `changelog` in the `[[package]]` \
                 block of the ones that should keep their own",
            ),
        );
    }
}

fn matrix_targets(config: &ReleaseConfig, out: &mut Vec<Finding>) {
    for entry in &config.packages {
        if entry.matrix && entry.targets.is_empty() {
            out.push(
                Finding::new(
                    Severity::Warning,
                    "matrix-without-targets",
                    format!(
                        "`{}` is a matrix build with no `[[package.targets]]`, so its build fans \
                         out to nothing.",
                        entry.name
                    ),
                )
                .about(&entry.name)
                .fix("add targets, or set `matrix = false`"),
            );
        }
    }
}

/// The first release whose `install.sh` reads `OTF_RELEASE_VERSION`. Pin anything older and the
/// generated workflow fetches a script that hardcodes `releases/latest/download`, so CI silently
/// installs whatever shipped most recently instead of the version the repo pinned.
const PIN_HONOURED_FROM: (u64, u64, u64) = (0, 26, 0);

/// `otf_release_version` decides which tool builds every release, so a pin that has quietly stopped
/// meaning what it says is worth naming.
fn tool_pin(config: &ReleaseConfig, out: &mut Vec<Finding>) {
    let Some(pin) = &config.otf_release_version else {
        return; // unset means "the version that generated the workflow", which is fine
    };
    let Some(pinned) = crate::git::parse_semver(pin.trim_start_matches('v')) else {
        out.push(
            Finding::new(
                Severity::Warning,
                "unparseable-tool-pin",
                format!("`otf_release_version = \"{pin}\"` is not a version tag."),
            )
            .fix("use a released tag, e.g. `v0.32.0`"),
        );
        return;
    };

    if pinned < PIN_HONOURED_FROM {
        let (major, minor, patch) = PIN_HONOURED_FROM;
        out.push(
            Finding::new(
                Severity::Error,
                "inert-tool-pin",
                format!(
                    "`otf_release_version = \"{pin}\"` predates v{major}.{minor}.{patch}, whose \
                     installer was the first to read `OTF_RELEASE_VERSION`. The workflow fetches \
                     that older script, which always downloads the *latest* release — so CI does \
                     not build with the pinned version at all, and silently follows whatever ships \
                     next."
                ),
            )
            .fix("raise the pin to a released version, then run `release upgrade --force`"),
        );
        return;
    }

    let running = env!("CARGO_PKG_VERSION");
    if let Some(current) = crate::git::parse_semver(running) {
        if pinned < current {
            out.push(
                Finding::new(
                    Severity::Suggestion,
                    "old-tool-pin",
                    format!(
                        "CI builds releases with `{pin}` while this binary is v{running}, so a \
                         release cut here uses a different tool than the one you tested with."
                    ),
                )
                .fix("raise `otf_release_version`, then run `release upgrade --force`"),
            );
        }
    }
}

/// A downloaded binary is only trustworthy if its origin can be proved. Checksums show it arrived
/// intact; only attestation shows who built it.
fn supply_chain(
    config: &ReleaseConfig,
    released: &[&Discovered],
    root: &Path,
    out: &mut Vec<Finding>,
) {
    for entry in config.packages.iter().filter(|p| p.is_build_only()) {
        if !entry.checksums {
            out.push(
                Finding::new(
                    Severity::Suggestion,
                    "no-checksums",
                    format!(
                        "`{}` ships release assets without a `checksums.txt`, so a download \
                         cannot be verified as intact.",
                        entry.name
                    ),
                )
                .about(&entry.name)
                .fix("set `checksums = true` in its `[[package]]` block"),
            );
        }
        if !entry.attest {
            out.push(
                Finding::new(
                    Severity::Suggestion,
                    "no-attestation",
                    format!(
                        "`{}` ships release assets with no build provenance. A checksum can be \
                         replaced by whoever replaced the asset; a signed attestation cannot.",
                        entry.name
                    ),
                )
                .about(&entry.name)
                .fix(
                    "set `attest = true` in its `[[package]]` block, then run `release upgrade \
                     --force` to add the workflow permissions",
                ),
            );
        }
    }

    // A repo-wide legacy format with no `{name}` matches every package that asks. In a repo with
    // one package that is exactly right; with several it silently hands one package's tag history
    // to all of them — including packages that never shipped, which then stop reading as first
    // releases and get bumped from a version they never published.
    // Packages in lockstep share that history rightly.
    if released.len() > 1 && !is_lockstep(config, root, released) {
        let nameless: Vec<&str> = config
            .legacy_tag_formats
            .iter()
            .filter(|format| !format.contains("{name}"))
            .map(String::as_str)
            .collect();
        if !nameless.is_empty() {
            out.push(
                Finding::new(
                    Severity::Warning,
                    "shared-legacy-tag-format",
                    format!(
                        "`legacy_tag_formats` contains {} with no `{{name}}`, and this repo \
                         releases {} packages. Such a format matches any package's tag, so every \
                         package reads the same release history — a package that never shipped \
                         looks released, and is bumped from a version it never published.",
                        nameless
                            .iter()
                            .map(|f| format!("`{f}`"))
                            .collect::<Vec<_>>()
                            .join(", "),
                        released.len()
                    ),
                )
                .fix(
                    "move it into the `[[package]]` block of the package whose tags it actually \
                     wrote, as `legacy_tag_formats`, and drop it from the repo-wide list",
                ),
            );
        }
    }

    // One finding for all of them, not one per package: an empty list is the same mistake with the
    // same fix everywhere it appears, and a repo that has it usually has it for every package —
    // which turned the suggestions section into a wall of identical lines.
    let mut empty: Vec<&str> = config
        .publish
        .ignore_paths
        .iter()
        // Only a released package is ever held to its changelog.
        .filter(|(name, globs)| globs.is_empty() && released.iter().any(|d| &d.pkg.name == *name))
        .map(|(name, _)| name.as_str())
        .collect();
    // `ignore_paths` is a HashMap, so without this the same config lists its packages in a
    // different order on every run.
    empty.sort_unstable();
    if !empty.is_empty() {
        out.push(
            Finding::new(
                Severity::Suggestion,
                "empty-ignore-paths",
                format!(
                    "`publish.ignore_paths` is an empty list for {} package(s), which does \
                     nothing: {}. A release is then blocked by a README-only or test-only change \
                     with no changelog notes.",
                    empty.len(),
                    empty.join(", ")
                ),
            )
            .fix(
                "list the globs that should not force changelog notes — `**/*.md` plus the \
                 ecosystem's test layout is what a new package now starts with — or remove the \
                 entries",
            ),
        );
    }
}

/// The resolved answers, so the report can be read without the config open beside it.
fn facts(config: &ReleaseConfig, released: &[&Discovered], out: &mut Vec<Finding>) {
    let adapters: Vec<&str> = config.adapters.iter().map(|e| e.label()).collect();
    out.push(Finding::new(
        Severity::Info,
        "setup",
        format!(
            "{} package(s) released across {}; tag format `{}`; {} changelog scope; {} changelog \
             strategy.",
            released.len(),
            if adapters.is_empty() {
                "no enabled ecosystems".to_string()
            } else {
                adapters.join(", ")
            },
            config.tag_format,
            match config.changelog_scope {
                crate::config::ChangelogScope::Root => "root",
                crate::config::ChangelogScope::Package => "package",
            },
            match config.changelog_strategy {
                crate::config::ChangelogStrategy::Curated => "curated",
                crate::config::ChangelogStrategy::Generated => "generated",
            },
        ),
    ));

    let tags = config.tag_formats();
    let mut lines: Vec<String> = released
        .iter()
        .map(|d| {
            let tag = tags
                .tag_for(&d.pkg.name, &d.pkg.version)
                .unwrap_or_else(|_| "<invalid tag format>".to_string());
            let mode = match config.package(&d.pkg.name) {
                Some(entry) if entry.is_build_only() => "build-only",
                Some(entry) if !entry.command.trim().is_empty() => "build + publish",
                Some(_) => "publish",
                None => "publish (no block)",
            };
            if d.pkg.version == crate::check::UNRELEASED_VERSION {
                return format!(
                    "{} has no version yet ({}); its first `release version` picks one ({mode})",
                    d.pkg.name, d.pkg.version
                );
            }
            format!("{} {} → {tag} ({mode})", d.pkg.name, d.pkg.version)
        })
        .collect();
    lines.sort();
    for line in lines {
        out.push(Finding::new(Severity::Info, "package", line));
    }
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Render a report for the terminal. Grouped by severity, worst first, with a one-line tally.
///
/// Styling is baked into the returned string rather than printed here, so the caller can send it
/// through `anstream` — which strips the escape sequences when stdout is a pipe. A `doctor` run
/// redirected to a file or read by CI stays plain text.
pub fn render(report: &Report) -> String {
    let mut s = String::new();
    let groups = [
        (Severity::Error, "Errors", ui::DANGER, ui::DANGER_MARK),
        (Severity::Warning, "Warnings", ui::WARN, ui::WARN_MARK),
        (Severity::Suggestion, "Suggestions", ui::INFO, ui::INFO_MARK),
        (Severity::Info, "Info", ui::DIM, "·"),
    ];

    for (severity, heading, style, mark) in groups {
        let group: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|f| f.severity == severity)
            .collect();
        if group.is_empty() {
            continue;
        }
        // The heading carries the severity's colour, so a wall of findings is scannable by band
        // rather than by reading every line.
        s.push_str(&format!(
            "\n{}\n",
            ui::paint(style.bold(), &format!("{heading} ({})", group.len()))
        ));
        for finding in group {
            // The code is what you grep for and what the docs index; give it the weight.
            s.push_str(&format!(
                "  {} {} {}\n",
                ui::paint(style, mark),
                ui::paint(ui::BOLD, finding.code),
                finding.message
            ));
            if let Some(fix) = &finding.fix {
                s.push_str(&format!("      {} {fix}\n", ui::paint(ui::DIM, "fix:")));
            }
        }
    }

    let (errors, warnings, suggestions) = (
        report.count(Severity::Error),
        report.count(Severity::Warning),
        report.count(Severity::Suggestion),
    );
    // The tally takes the colour of the worst thing in it, so the last line of a long report is
    // the verdict and not just arithmetic.
    let verdict = if errors > 0 {
        ui::DANGER
    } else if warnings > 0 {
        ui::WARN
    } else {
        ui::DIM
    };
    s.push_str(&format!(
        "\n{}\n",
        ui::paint(
            verdict,
            &format!("{errors} error(s), {warnings} warning(s), {suggestions} suggestion(s).")
        )
    ));
    if errors == 0 && warnings == 0 {
        s.push_str(&format!(
            "{} {}\n",
            ui::paint(ui::OK, ui::OK_MARK),
            "Release setup looks healthy."
        ));
    }
    s
}

/// The report as JSON, for CI and other programs. Findings keep the report's order, worst first.
///
/// Keys are only ever added to this: `code` and `severity` are what a caller matches on, and
/// `message` and `fix` are prose that may be reworded.
pub fn render_json(report: &Report) -> String {
    let (errors, warnings) = (
        report.count(Severity::Error),
        report.count(Severity::Warning),
    );
    let findings: Vec<_> = report
        .findings
        .iter()
        .map(|f| {
            serde_json::json!({
                "severity": f.severity.label(),
                "code": f.code,
                "package": f.package,
                "message": f.message,
                "fix": f.fix,
            })
        })
        .collect();
    let json = serde_json::json!({
        "healthy": errors == 0 && warnings == 0,
        "errors": errors,
        "warnings": warnings,
        "suggestions": report.count(Severity::Suggestion),
        "findings": findings,
    });
    format!("{json:#}\n")
}

/// Counts by severity, for a caller that wants them without walking the findings.
pub fn tally(report: &Report) -> HashMap<Severity, usize> {
    let mut counts = HashMap::new();
    for finding in &report.findings {
        *counts.entry(finding.severity).or_insert(0) += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ChangelogScope, Discovery, Mode, PackageEntry, Setup, Target};
    use std::path::PathBuf;

    fn pkg(name: &str, version: &str, manifest: &str) -> Pkg {
        Pkg {
            name: name.to_string(),
            version: version.to_string(),
            manifest_path: PathBuf::from(manifest),
            changelog_path: PathBuf::from(manifest)
                .parent()
                .unwrap_or(Path::new("."))
                .join("CHANGELOG.md"),
            publishable: true,
            internal_deps: Vec::new(),
        }
    }

    fn found(ecosystem: Ecosystem, pkg: Pkg, build: Option<&str>) -> Discovered {
        Discovered {
            ecosystem,
            pkg,
            build_command: build.map(str::to_string),
        }
    }

    /// A cargo matrix package building two triples, for the `targets` filter checks.
    fn matrix_entry(name: &str) -> PackageEntry {
        PackageEntry {
            mode: Mode::BuildOnly,
            matrix: true,
            targets: vec![
                Target::resolved("linux", "x86_64"),
                Target::resolved("windows", "x86_64"),
            ],
            command: "cargo build --release --target {triple}".into(),
            ..entry(name, Ecosystem::Cargo)
        }
    }

    fn entry(name: &str, ecosystem: Ecosystem) -> PackageEntry {
        PackageEntry {
            name: name.to_string(),
            adapter: ecosystem,
            mode: Mode::Publish,
            matrix: false,
            targets: Vec::new(),
            command: String::new(),
            artifacts: String::new(),
            bin_name: None,
            compress: None,
            manifest: None,
            version_field: None,
            publish: None,
            archive: None,
            checksums: false,
            attest: false,
            provenance: false,
            include: Vec::new(),
            executable: None,
            tag_format: None,
            legacy_tag_formats: Vec::new(),
            changelog: None,
            setup: None,
            env: Default::default(),
        }
    }

    /// A changelog `release version` has already cut a version in.
    fn write_released_changelog(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("CHANGELOG.md"),
            "# Changelog\n\n## [Unreleased]\n\n## [0.0.1] - 2026-01-01\n\n- x\n",
        )
        .unwrap();
    }

    fn codes(report: &Report, severity: Severity) -> Vec<&str> {
        report
            .findings
            .iter()
            .filter(|f| f.severity == severity)
            .map(|f| f.code)
            .collect()
    }

    /// Adding a `[[package]]` does not touch the generated workflow, so a package configured after
    /// the last `upgrade` is versioned and tagged and then builds nothing. Nothing else in the tool
    /// reads release.yml, so without this the first sign is an empty GitHub Release.
    #[test]
    fn flags_a_package_with_no_job_in_the_generated_workflow() {
        let tmp = tempfile::tempdir().unwrap();
        let workflows = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows).unwrap();

        let mut config = ReleaseConfig {
            adapters: vec![Ecosystem::Cargo],
            ..ReleaseConfig::default()
        };
        config.packages = vec![
            PackageEntry {
                mode: Mode::BuildOnly,
                ..entry("es-runtime-cli", Ecosystem::Cargo)
            },
            PackageEntry {
                mode: Mode::BuildOnly,
                ..entry("es-runtime-dev-cli", Ecosystem::Cargo)
            },
        ];
        // A workflow generated when only the first package existed.
        std::fs::write(
            workflows.join("release.yml"),
            "jobs:\n  github-release-es-runtime-cli:\n    runs-on: ubuntu-latest\n",
        )
        .unwrap();

        let report = audit(&config, &[], tmp.path());
        let finding = report
            .findings
            .iter()
            .find(|f| f.code == "stale-workflow")
            .expect("missing job is reported");
        assert_eq!(finding.severity, Severity::Error);
        assert!(
            finding.message.contains("es-runtime-dev-cli"),
            "{finding:?}"
        );
        assert!(
            !finding.message.contains("es-runtime-cli (expected"),
            "the package that does have a job must not be listed: {finding:?}"
        );
    }

    /// An inline-build npm package has no `build-` job by design — the generator builds it inside
    /// `publish-<slug>`. This check used to demand one anyway, so a workflow `init` had just
    /// written failed its own audit and `upgrade --force` could never clear it.
    #[test]
    fn an_inline_build_package_is_matched_by_its_publish_job() {
        let tmp = tempfile::tempdir().unwrap();
        let workflows = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows).unwrap();

        let mut config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            ..ReleaseConfig::default()
        };
        config.packages = vec![PackageEntry {
            command: "npm run build".into(),
            ..entry("@acme/lib", Ecosystem::Npm)
        }];
        // Exactly what the generator emits for it: a publish job, no build job.
        std::fs::write(
            workflows.join("release.yml"),
            "jobs:\n  publish-acme-lib:\n    runs-on: ubuntu-latest\n",
        )
        .unwrap();

        let report = audit(&config, &[], tmp.path());
        assert!(!codes(&report, Severity::Error).contains(&"stale-workflow"));
    }

    /// The same package really added after the last `upgrade` is still caught — the fix narrowed
    /// which job name is expected, it did not stop checking.
    #[test]
    fn an_inline_build_package_with_no_publish_job_is_still_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let workflows = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows).unwrap();

        let mut config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            ..ReleaseConfig::default()
        };
        config.packages = vec![PackageEntry {
            command: "npm run build".into(),
            ..entry("@acme/lib", Ecosystem::Npm)
        }];
        std::fs::write(workflows.join("release.yml"), "jobs:\n  check-release:\n").unwrap();

        let report = audit(&config, &[], tmp.path());
        let finding = report
            .findings
            .iter()
            .find(|f| f.code == "stale-workflow")
            .expect("a package with no job at all is still reported");
        assert!(finding.message.contains("publish-acme-lib"), "{finding:?}");
    }

    /// `save` then `load` must survive a `[setup]` intact. A struct mixing scalars with a nested
    /// map is where TOML serialization goes wrong — a table emitted before the values that follow
    /// it is not valid TOML, and the failure would land in the user's committed config.
    #[test]
    fn a_setup_block_round_trips_through_release_toml() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            setup: Setup {
                uses: Some("./.github/actions/setup-tsr".into()),
                with: Setup::parse_with("esdev=true, quiet=false").unwrap(),
                run: vec!["echo hi".into()],
                ..Setup::default()
            }
            .into(),
            ..ReleaseConfig::default()
        };
        config.packages = vec![entry("@acme/lib", Ecosystem::Npm)];

        config.save(tmp.path()).unwrap();
        let loaded = ReleaseConfig::load(tmp.path()).unwrap();

        assert_eq!(loaded.setup, config.setup);
    }

    /// A multi-step list must survive the same round trip, and it is the harder case: TOML array
    /// tables interleaved with the nested `with` map of each element.
    #[test]
    fn a_setup_list_round_trips_through_release_toml() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            setup: vec![
                Setup {
                    uses: Some("./.github/actions/setup-tsr".into()),
                    with: Setup::parse_with("esdev=true").unwrap(),
                    ..Setup::default()
                },
                Setup {
                    uses: Some("./.github/actions/setup-esdev".into()),
                    with: Setup::parse_with("quiet=false").unwrap(),
                    run: vec!["echo hi".into()],
                    targets: vec!["x86_64-unknown-linux-gnu".into()],
                    jobs: Vec::new(),
                },
            ]
            .into(),
            ..ReleaseConfig::default()
        };
        config.packages = vec![entry("@acme/lib", Ecosystem::Npm)];

        config.save(tmp.path()).unwrap();
        let text = std::fs::read_to_string(ReleaseConfig::path(tmp.path())).unwrap();
        assert!(text.contains("[[setup]]"), "{text}");

        assert_eq!(ReleaseConfig::load(tmp.path()).unwrap().setup, config.setup);
    }

    /// A `release.toml` written before the list existed keeps working: one `[setup]` table reads as
    /// a one-step list. Rewriting it as `[[setup]]` is the only change a `config` save makes.
    #[test]
    fn a_single_setup_table_still_parses_as_a_one_step_list() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            ReleaseConfig::path(tmp.path()),
            "adapters = [\"npm\"]\n[setup]\nuses = \"./.github/actions/setup-tsr\"\n",
        )
        .unwrap();

        let loaded = ReleaseConfig::load(tmp.path()).unwrap();
        assert_eq!(loaded.setup.steps().len(), 1);
        assert_eq!(
            loaded.setup.steps()[0].uses.as_deref(),
            Some("./.github/actions/setup-tsr")
        );
    }

    /// A triple no package builds never matches `matrix.triple`, so the step is skipped on every
    /// row and the build fails later at the command that needed the tool.
    #[test]
    fn flags_a_targets_triple_that_no_package_builds() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ReleaseConfig {
            adapters: vec![Ecosystem::Cargo],
            setup: Setup {
                uses: Some("./.github/actions/setup-tsr".into()),
                targets: vec![
                    "x86_64-unknown-linux-gnu".into(),
                    "sparc-sun-solaris".into(),
                ],
                ..Setup::default()
            }
            .into(),
            packages: vec![matrix_entry("cli")],
            ..ReleaseConfig::default()
        };

        let report = audit(&config, &[], tmp.path());
        let finding = report
            .findings
            .iter()
            .find(|f| f.code == "setup-targets-unknown")
            .expect("expected setup-targets-unknown");
        assert!(finding.message.contains("sparc-sun-solaris"), "{finding:?}");
        assert!(
            !finding.message.contains("x86_64-unknown-linux-gnu"),
            "a triple the package does build is not reported: {finding:?}"
        );
    }

    /// A `targets` filter selects matrix rows. On a package with no matrix there are none, so the
    /// step is emitted in no job at all — invisible in the generated YAML.
    #[test]
    fn flags_a_targets_filter_with_no_matrix_to_run_on() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            setup: Setup {
                uses: Some("./.github/actions/setup-tsr".into()),
                targets: vec!["x86_64-unknown-linux-gnu".into()],
                ..Setup::default()
            }
            .into(),
            packages: vec![entry("@acme/lib", Ecosystem::Npm)],
            ..ReleaseConfig::default()
        };

        let report = audit(&config, &[], tmp.path());
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.code == "setup-targets-never-runs"),
            "{report:?}"
        );
    }

    /// A filter naming every triple the package builds selects nothing, so it is noise the config
    /// is better without.
    #[test]
    fn flags_a_targets_filter_that_names_every_target() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ReleaseConfig {
            adapters: vec![Ecosystem::Cargo],
            setup: Setup {
                uses: Some("./.github/actions/setup-tsr".into()),
                targets: vec![
                    "x86_64-unknown-linux-gnu".into(),
                    "x86_64-pc-windows-msvc".into(),
                ],
                ..Setup::default()
            }
            .into(),
            packages: vec![matrix_entry("cli")],
            ..ReleaseConfig::default()
        };

        let report = audit(&config, &[], tmp.path());
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.code == "setup-targets-redundant"),
            "{report:?}"
        );
    }

    /// The repo's actual workaround: a cache keyed on `matrix.triple`, filtered to every triple so
    /// it stays out of jobs with no matrix. Dropping the filter, as the plain suggestion says,
    /// would break it — so the advice is to say the same thing with `jobs`.
    #[test]
    fn an_every_triple_filter_on_a_matrix_reading_step_suggests_jobs() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = |targets: Vec<String>, jobs: Vec<JobKind>| Setup {
            uses: Some("Swatinem/rust-cache@v2".into()),
            with: [(
                "shared-key".to_string(),
                "release-${{ matrix.triple }}".to_string(),
            )]
            .into(),
            targets,
            jobs,
            ..Setup::default()
        };
        let audit_with = |step: Setup| {
            let mut pkg = matrix_entry("cli");
            pkg.setup = Some(step.into());
            let config = ReleaseConfig {
                adapters: vec![Ecosystem::Cargo],
                packages: vec![pkg],
                ..ReleaseConfig::default()
            };
            audit(&config, &[], tmp.path())
        };

        let every = vec![
            "x86_64-unknown-linux-gnu".to_string(),
            "x86_64-pc-windows-msvc".to_string(),
        ];
        let report = audit_with(cache(every, vec![]));
        let redundant = report
            .findings
            .iter()
            .find(|f| f.code == "setup-targets-redundant")
            .expect("still reported");
        assert!(
            redundant
                .fix
                .as_deref()
                .unwrap()
                .contains("jobs = [\"build\"]"),
            "{redundant:?}"
        );

        // Unfiltered, it reaches the publish and release jobs with an empty key.
        let report = audit_with(cache(vec![], vec![]));
        assert!(codes(&report, Severity::Warning).contains(&"setup-matrix-outside-build"));

        // Scoped with `jobs`, there is nothing to say.
        let report = audit_with(cache(vec![], vec![JobKind::Build]));
        assert!(
            !report.findings.iter().any(|f| f.code.starts_with("setup-")),
            "{report:?}"
        );
    }

    /// An empty `[setup]` is not written at all, so enabling the feature does not churn the config
    /// of every repo that never asked for it.
    #[test]
    fn an_empty_setup_is_not_serialized() {
        let tmp = tempfile::tempdir().unwrap();
        ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            ..ReleaseConfig::default()
        }
        .save(tmp.path())
        .unwrap();

        let text = std::fs::read_to_string(tmp.path().join("release.toml")).unwrap();
        assert!(!text.contains("[setup]"), "{text}");
    }

    fn workflow(root: &Path, name: &str, text: &str) {
        let dir = root.join(".github/workflows");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), text).unwrap();
    }

    const OLD_CI: &str = "jobs:\n  test:\n    steps:\n      - uses: actions/checkout@v4\n      \
                          - uses: \"actions/setup-node@v4.1.0\"  # pinned\n      - uses: \
                          dtolnay/rust-toolchain@stable\n      - uses: \
                          actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683\n";

    /// actions/checkout before v6 clones as SHA-1, so in a SHA-256 repository every job dies at
    /// its first step with "mismatched algorithms". The workflow is on disk; the failure need not
    /// wait for CI.
    #[test]
    fn an_old_checkout_in_a_sha256_repo_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        workflow(tmp.path(), "ci.yml", OLD_CI);

        let mut out = Vec::new();
        outdated_actions_in(tmp.path(), true, &[], &mut out);

        let error = out
            .iter()
            .find(|f| f.code == "checkout-sha256")
            .expect("old checkout in a SHA-256 repo is reported");
        assert_eq!(error.severity, Severity::Error);
        assert!(error.message.contains("`actions/checkout@v4`"), "{error:?}");
        assert!(
            error.message.contains(".github/workflows/ci.yml"),
            "{error:?}"
        );
        assert!(error.fix.as_deref().unwrap().contains("@v7"), "{error:?}");

        // The other outdated pin is still mentioned, as a suggestion of its own.
        let suggestion = out.iter().find(|f| f.code == "outdated-action").unwrap();
        assert_eq!(suggestion.severity, Severity::Suggestion);
        assert!(suggestion.message.contains("actions/setup-node@v4.1.0"));
        assert!(
            !suggestion.message.contains("`actions/checkout@v4`"),
            "{suggestion:?}"
        );
    }

    /// In a SHA-1 repository an old checkout still works, so it is only a suggestion — and branch
    /// or commit-SHA pins carry no version to compare and are left alone.
    #[test]
    fn an_old_checkout_in_a_sha1_repo_is_a_suggestion() {
        let tmp = tempfile::tempdir().unwrap();
        workflow(tmp.path(), "ci.yml", OLD_CI);

        let mut out = Vec::new();
        outdated_actions_in(tmp.path(), false, &[], &mut out);

        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].code, "outdated-action");
        assert_eq!(out[0].severity, Severity::Suggestion);
        assert!(out[0].message.contains("`actions/checkout@v4` (now `@v7`)"));
        assert!(!out[0].message.contains("rust-toolchain"));
        assert!(!out[0].message.contains("11bd7190"));
        assert!(out[0]
            .fix
            .as_deref()
            .unwrap()
            .starts_with("in `.github/workflows/ci.yml`"));
    }

    /// A generated workflow is fixed by regenerating it, not by hand.
    #[test]
    fn a_stamped_workflow_is_fixed_by_upgrade() {
        let tmp = tempfile::tempdir().unwrap();
        workflow(tmp.path(), "release.yml", &crate::stamp::stamp(OLD_CI));

        let mut out = Vec::new();
        outdated_actions_in(tmp.path(), true, &[], &mut out);

        assert!(!out.is_empty());
        for finding in &out {
            assert!(finding.fix.as_deref().unwrap().contains("release upgrade"));
        }
    }

    /// A pin written in a `[[setup]]` step is copied into the workflow as-is, so `upgrade` alone
    /// would regenerate the same old pin. The fix has to name release.toml.
    #[test]
    fn a_pin_from_release_toml_is_fixed_there() {
        let tmp = tempfile::tempdir().unwrap();
        let body = "      - uses: actions/checkout@v4\n      - uses: actions/setup-node@v4\n";
        workflow(tmp.path(), "release.yml", &crate::stamp::stamp(body));

        let mut out = Vec::new();
        outdated_actions_in(tmp.path(), false, &["actions/setup-node@v4"], &mut out);

        let fix = out[0].fix.as_deref().unwrap();
        assert!(
            fix.starts_with("in release.toml, change `actions/setup-node@v4`"),
            "{fix}"
        );
        assert!(!fix.contains("checkout"), "{fix}");
        assert!(fix.contains("release upgrade"), "{fix}");
    }

    #[test]
    fn current_pins_are_not_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let current: String = crate::actions::ALL
            .iter()
            .map(|a| format!("      - uses: {}\n", a.uses()))
            .collect();
        workflow(tmp.path(), "release.yaml", &current);

        let mut out = Vec::new();
        outdated_actions_in(tmp.path(), true, &[], &mut out);
        assert!(out.is_empty(), "{out:?}");
    }

    /// `uses: ./…` is resolved against the checkout, so a path that is not in the repo fails the
    /// job at startup — before the build, and with no mention of which package caused it.
    #[test]
    fn flags_a_setup_action_that_is_not_in_the_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            setup: Setup {
                uses: Some("./.github/actions/setup-tsr".into()),
                ..Setup::default()
            }
            .into(),
            ..ReleaseConfig::default()
        };

        let report = audit(&config, &[], tmp.path());
        let finding = report
            .findings
            .iter()
            .find(|f| f.code == "setup-action-missing")
            .expect("a missing local action is reported");
        assert_eq!(finding.severity, Severity::Error);
        assert!(finding.message.contains("setup-tsr"), "{finding:?}");
    }

    #[test]
    fn a_setup_action_that_exists_is_not_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let action = tmp.path().join(".github/actions/setup-tsr");
        std::fs::create_dir_all(&action).unwrap();
        std::fs::write(action.join("action.yml"), "runs:\n  using: composite\n").unwrap();

        let config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            setup: Setup {
                uses: Some("./.github/actions/setup-tsr".into()),
                ..Setup::default()
            }
            .into(),
            ..ReleaseConfig::default()
        };

        let report = audit(&config, &[], tmp.path());
        assert!(!codes(&report, Severity::Error).contains(&"setup-action-missing"));
    }

    /// A published action is resolved by GitHub, not from the checkout, so there is nothing on disk
    /// to look for and reporting it would be a false alarm on every repo that uses one.
    #[test]
    fn a_published_setup_action_is_not_checked_against_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            setup: Setup {
                uses: Some("acme/setup-tsr@v1".into()),
                ..Setup::default()
            }
            .into(),
            ..ReleaseConfig::default()
        };

        let report = audit(&config, &[], tmp.path());
        assert!(!codes(&report, Severity::Error).contains(&"setup-action-missing"));
    }

    /// No workflow at all is `init`'s problem, not this check's — reporting it here would fire on
    /// every repo mid-setup.
    #[test]
    fn a_repo_with_no_workflow_yet_is_not_reported_as_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = ReleaseConfig {
            adapters: vec![Ecosystem::Cargo],
            ..ReleaseConfig::default()
        };
        config.packages = vec![PackageEntry {
            mode: Mode::BuildOnly,
            ..entry("cli", Ecosystem::Cargo)
        }];

        let report = audit(&config, &[], tmp.path());
        assert!(!codes(&report, Severity::Error).contains(&"stale-workflow"));
    }

    #[test]
    fn flags_a_generated_workflow_edited_by_hand() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ReleaseConfig::default();
        let path = tmp.path().join(".github/workflows/release.yml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let generated = crate::stamp::stamp("name: Release\njobs: {}\n");

        std::fs::write(&path, &generated).unwrap();
        let report = audit(&config, &[], tmp.path());
        assert!(!codes(&report, Severity::Warning).contains(&"workflow-hand-edited"));

        std::fs::write(&path, generated.replace("{}", "{ hand: 1 }")).unwrap();
        let report = audit(&config, &[], tmp.path());
        assert!(codes(&report, Severity::Warning).contains(&"workflow-hand-edited"));
    }

    /// The mistake this catches is one I walked a user into: `legacy_tag_formats = ["v{version}"]`
    /// looks like it restores one crate's history and silently gives it to every crate in the repo.
    #[test]
    fn flags_a_repo_wide_legacy_format_that_every_package_would_match() {
        let mut config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            legacy_tag_formats: vec!["v{version}".to_string()],
            ..ReleaseConfig::default()
        };
        config.packages = vec![
            entry("cli", Ecosystem::Cargo),
            entry("dev-cli", Ecosystem::Cargo),
        ];
        let discovered = vec![
            found(
                Ecosystem::Cargo,
                pkg("cli", "0.23.0", "crates/cli/Cargo.toml"),
                None,
            ),
            found(
                Ecosystem::Cargo,
                pkg("dev-cli", "0.1.0", "crates/dev-cli/Cargo.toml"),
                None,
            ),
        ];

        let report = audit(&config, &discovered, Path::new("/repo"));
        assert!(
            codes(&report, Severity::Warning).contains(&"shared-legacy-tag-format"),
            "{report:?}"
        );

        // Scoping it to the package that owned those tags is the fix, and silences it.
        config.legacy_tag_formats.clear();
        config.packages[0].legacy_tag_formats = vec!["v{version}".to_string()];
        let report = audit(&config, &discovered, Path::new("/repo"));
        assert!(
            !codes(&report, Severity::Warning).contains(&"shared-legacy-tag-format"),
            "{report:?}"
        );
    }

    /// A single-package repo is exactly where a nameless legacy format is correct.
    #[test]
    fn a_single_package_repo_may_use_a_nameless_legacy_format() {
        let mut config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            legacy_tag_formats: vec!["v{version}".to_string()],
            ..ReleaseConfig::default()
        };
        config.packages = vec![entry("cli", Ecosystem::Cargo)];
        let discovered = vec![found(
            Ecosystem::Cargo,
            pkg("cli", "0.23.0", "crates/cli/Cargo.toml"),
            None,
        )];

        let report = audit(&config, &discovered, Path::new("/repo"));
        assert!(!codes(&report, Severity::Warning).contains(&"shared-legacy-tag-format"));
    }

    #[test]
    fn flags_packages_that_share_a_nameless_tag_line() {
        let config = ReleaseConfig {
            tag_format: "v{version}".to_string(),
            packages: vec![
                entry("esrun", Ecosystem::Cargo),
                entry("@x/driver", Ecosystem::Npm),
            ],
            ..ReleaseConfig::default()
        };
        let discovered = vec![
            found(Ecosystem::Cargo, pkg("esrun", "0.23.0", "Cargo.toml"), None),
            found(
                Ecosystem::Npm,
                pkg("@x/driver", "0.0.1", "packages/driver/package.json"),
                None,
            ),
        ];

        let report = audit(&config, &discovered, Path::new("/repo"));
        assert!(
            codes(&report, Severity::Error).contains(&"tag-collision"),
            "{report:?}"
        );

        // Scoping one of them off the shared line resolves it.
        let mut scoped = config;
        scoped.packages[1].tag_format = Some("{name}@{version}".to_string());
        let report = audit(&scoped, &discovered, Path::new("/repo"));
        assert!(
            !codes(&report, Severity::Error).contains(&"tag-collision"),
            "{report:?}"
        );
    }

    #[test]
    fn flags_two_packages_already_resolving_to_one_tag() {
        let config = ReleaseConfig {
            tag_format: "v{version}".to_string(),
            packages: vec![
                entry("esrun", Ecosystem::Cargo),
                entry("esdev", Ecosystem::Cargo),
            ],
            ..ReleaseConfig::default()
        };
        // Both inherit one lockstep workspace version — the second binary's release is skipped.
        let discovered = vec![
            found(
                Ecosystem::Cargo,
                pkg("esrun", "0.24.0", "crates/cli/Cargo.toml"),
                None,
            ),
            found(
                Ecosystem::Cargo,
                pkg("esdev", "0.24.0", "crates/dev/Cargo.toml"),
                None,
            ),
        ];

        let report = audit(&config, &discovered, Path::new("/repo"));
        let errors = codes(&report, Severity::Error);
        assert!(errors.contains(&"tag-collision-now"), "{report:?}");
    }

    #[test]
    fn a_lockstep_group_of_registry_crates_may_share_one_tag() {
        let mut config = ReleaseConfig {
            tag_format: "v{version}".to_string(),
            changelog_scope: ChangelogScope::Root,
            packages: vec![
                entry("pdf", Ecosystem::Cargo),
                entry("pdf-font", Ecosystem::Cargo),
                entry("pdf-text", Ecosystem::Cargo),
            ],
            ..ReleaseConfig::default()
        };
        let discovered = vec![
            found(
                Ecosystem::Cargo,
                pkg("pdf", "0.1.0", "crates/pdf/Cargo.toml"),
                None,
            ),
            found(
                Ecosystem::Cargo,
                pkg("pdf-font", "0.1.0", "crates/font/Cargo.toml"),
                None,
            ),
            found(
                Ecosystem::Cargo,
                pkg("pdf-text", "0.1.0", "crates/text/Cargo.toml"),
                None,
            ),
        ];

        // One version, one changelog, registry-only: one tag and one release is the intent.
        let report = audit(&config, &discovered, Path::new("/repo"));
        let errors = codes(&report, Severity::Error);
        assert!(!errors.contains(&"tag-collision"), "{report:?}");
        assert!(!errors.contains(&"tag-collision-now"), "{report:?}");

        // A build-only member needs a release of its own for its assets.
        config.packages[2].mode = Mode::BuildOnly;
        let report = audit(&config, &discovered, Path::new("/repo"));
        assert!(
            codes(&report, Severity::Error).contains(&"tag-collision"),
            "{report:?}"
        );
    }

    #[test]
    fn flags_a_released_package_with_no_block_and_an_unbuilt_publish() {
        let tmp = tempfile::tempdir().unwrap();
        write_released_changelog(&tmp.path().join("packages/driver"));
        let config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            packages: vec![PackageEntry {
                // Declares a build script, configured with no command.
                ..entry("@x/driver", Ecosystem::Npm)
            }],
            ..ReleaseConfig::default()
        };
        let discovered = vec![
            found(
                Ecosystem::Npm,
                pkg("@x/driver", "0.0.1", "packages/driver/package.json"),
                Some("npm run build"),
            ),
            found(
                Ecosystem::Npm,
                pkg("@x/types", "0.1.0", "packages/types/package.json"),
                None,
            ),
        ];

        let report = audit(&config, &discovered, tmp.path());
        let errors = codes(&report, Severity::Error);
        assert!(errors.contains(&"unbuilt-publish"), "{report:?}");
        assert!(
            codes(&report, Severity::Suggestion).contains(&"missing-package-block"),
            "`@x/types` needs no build, so it ships without a block: {report:?}"
        );
        // The fix names the exact command the adapter detected.
        let unbuilt = report
            .findings
            .iter()
            .find(|f| f.code == "unbuilt-publish")
            .unwrap();
        assert_eq!(
            unbuilt.fix.as_deref(),
            Some("set `command = \"npm run build\"` in its `[[package]]` block")
        );

        // A package with no build script at all is reported as a fact, not an error; the one
        // that needs building is already an error and is not repeated here.
        let as_is = report
            .findings
            .iter()
            .find(|f| f.code == "publish-without-build")
            .expect("source-only packages are listed");
        assert_eq!(as_is.severity, Severity::Info);
        assert!(as_is.message.contains("@x/types"), "{as_is:?}");
        assert!(!as_is.message.contains("@x/driver"), "{as_is:?}");
    }

    #[test]
    fn flags_only_the_discovery_entries_that_match_no_package() {
        let tmp = tempfile::tempdir().unwrap();
        for dir in ["packages/postgres", "packages/legacy"] {
            std::fs::create_dir_all(tmp.path().join(dir)).unwrap();
            std::fs::write(tmp.path().join(dir).join("package.json"), "{}").unwrap();
        }
        let config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            adapters: vec![Ecosystem::Npm],
            discovery: Discovery {
                npm: [
                    // The same package, spelled every way the adapter accepts.
                    "packages/postgres",
                    "./packages/*",
                    "packages/postgres/",
                    "!packages/legacy",
                    // Moved, and the declaration was left behind.
                    "packages/types",
                    "lib/*",
                ]
                .map(String::from)
                .to_vec(),
            },
            packages: vec![entry("@x/postgres", Ecosystem::Npm)],
            ..ReleaseConfig::default()
        };
        let discovered = vec![found(
            Ecosystem::Npm,
            pkg("@x/postgres", "0.0.1", "packages/postgres/package.json"),
            None,
        )];

        let report = audit(&config, &discovered, tmp.path());
        let flagged: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.code == "discovery-matches-nothing")
            .map(|f| f.message.split('`').nth(3).unwrap())
            .collect();
        assert_eq!(flagged, ["packages/types", "lib/*"], "{report:?}");
    }

    /// The PDF repo: a crate added to a lockstep workspace before its block was written. It ships
    /// with the others, but was reported as three errors, two of them about a tag shared on purpose.
    #[test]
    fn a_lockstep_crate_without_a_block_is_not_an_error() {
        let config = ReleaseConfig {
            tag_format: "v{version}".to_string(),
            adapters: vec![Ecosystem::Cargo],
            changelog_scope: ChangelogScope::Root,
            legacy_tag_formats: vec!["release-{version}".to_string()],
            packages: vec![entry("pdf", Ecosystem::Cargo)],
            ..ReleaseConfig::default()
        };
        let mut discovered = vec![
            found(
                Ecosystem::Cargo,
                pkg("pdf", "0.5.0", "crates/pdf/Cargo.toml"),
                None,
            ),
            found(
                Ecosystem::Cargo,
                pkg("pdf-write", "0.5.0", "crates/write/Cargo.toml"),
                None,
            ),
        ];
        let report = audit(&config, &discovered, Path::new("/repo"));
        assert!(!report.has_errors(), "{report:?}");
        assert!(codes(&report, Severity::Suggestion).contains(&"missing-package-block"));
        assert!(!codes(&report, Severity::Warning).contains(&"shared-legacy-tag-format"));

        // A generic package has only its tag to say it shipped, so it cannot share one.
        discovered[1].ecosystem = Ecosystem::Generic;
        let report = audit(&config, &discovered, Path::new("/repo"));
        assert!(codes(&report, Severity::Error).contains(&"tag-collision"));
    }

    #[test]
    fn a_missing_block_is_an_error_when_the_package_would_not_ship_right() {
        let tmp = tempfile::tempdir().unwrap();
        write_released_changelog(&tmp.path().join("a"));
        let config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            adapters: vec![Ecosystem::Npm, Ecosystem::Cargo],
            ..ReleaseConfig::default()
        };
        let severity = |ecosystem, build| {
            let discovered = [found(ecosystem, pkg("a", "1.0.0", "a/manifest"), build)];
            audit(&config, &discovered, tmp.path())
                .findings
                .iter()
                .find(|f| f.code == "missing-package-block")
                .map(|f| f.severity)
        };
        let suggestion = Some(Severity::Suggestion);
        let error = Some(Severity::Error);
        assert_eq!(severity(Ecosystem::Npm, None), suggestion);
        assert_eq!(severity(Ecosystem::Npm, Some("npm run build")), error);
        // No cargo package is configured, so the workflow has no cargo publish job.
        assert_eq!(severity(Ecosystem::Cargo, None), error);
    }

    /// ES-Runtime's drivers: in the repo, unreleased on purpose. `publish` holds them back, so
    /// failing the audit over them claimed a problem that could not happen yet.
    #[test]
    fn an_unbuilt_package_is_an_error_only_once_it_has_been_released() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a");
        std::fs::create_dir_all(&dir).unwrap();
        let unreleased = "# Changelog\n\n## [Unreleased]\n\n- first\n";
        let cut = format!("{unreleased}\n## [0.1.0] - 2026-01-01\n\n- x\n");
        for (version, changelog, severity) in [
            ("0.0.0", Some(unreleased), Severity::Suggestion),
            ("0.1.0", Some(unreleased), Severity::Suggestion),
            ("0.1.0", None, Severity::Suggestion),
            // A root changelog holds other packages' releases; the sentinel still decides.
            ("0.0.0", Some(cut.as_str()), Severity::Suggestion),
            ("0.1.0", Some(cut.as_str()), Severity::Error),
            // Released before, and at a version not cut yet: the next release ships it unbuilt.
            ("0.2.0", Some(cut.as_str()), Severity::Error),
        ] {
            let _ = std::fs::remove_file(dir.join("CHANGELOG.md"));
            if let Some(text) = changelog {
                std::fs::write(dir.join("CHANGELOG.md"), text).unwrap();
            }
            let discovered = [found(
                Ecosystem::Npm,
                pkg("a", version, "a/package.json"),
                Some("npm run build"),
            )];
            for (packages, code) in [
                (vec![], "missing-package-block"),
                (vec![entry("a", Ecosystem::Npm)], "unbuilt-publish"),
            ] {
                let config = ReleaseConfig {
                    packages,
                    ..ReleaseConfig::default()
                };
                let report = audit(&config, &discovered, tmp.path());
                assert!(
                    codes(&report, severity).contains(&code),
                    "{version} {changelog:?} {code}: {report:?}"
                );
            }
        }
    }

    #[test]
    fn a_placeholder_version_is_normal_until_a_release_was_cut_for_it() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a");
        std::fs::create_dir_all(&dir).unwrap();
        let config = ReleaseConfig {
            packages: vec![entry("a", Ecosystem::Npm)],
            ..ReleaseConfig::default()
        };
        let discovered = [found(
            Ecosystem::Npm,
            pkg("a", "0.0.0", "a/package.json"),
            None,
        )];
        let audit_with = |changelog: &str| {
            std::fs::write(dir.join("CHANGELOG.md"), changelog).unwrap();
            audit(&config, &discovered, tmp.path())
        };

        let waiting = audit_with("# Changelog\n\n## [Unreleased]\n\n- first\n");
        assert!(!waiting.has_errors(), "{waiting:?}");
        let line = waiting
            .findings
            .iter()
            .find(|f| f.code == "package")
            .unwrap();
        assert!(line.message.contains("no version yet"), "{line:?}");
        assert!(!line.message.contains('→'), "{line:?}");

        let cut =
            audit_with("# Changelog\n\n## [Unreleased]\n\n## [0.0.0] - 2026-12-22\n\n- first\n");
        let error = cut
            .findings
            .iter()
            .find(|f| f.code == "placeholder-release")
            .unwrap();
        assert_eq!(error.severity, Severity::Error);
        assert!(error.message.starts_with("`a` "), "{error:?}");
        assert!(error.fix.as_ref().unwrap().contains("a/CHANGELOG.md"));
    }

    #[test]
    fn a_package_built_by_its_own_publish_hook_is_not_unbuilt() {
        let tmp = tempfile::tempdir().unwrap();
        write_released_changelog(tmp.path());
        let mut config = ReleaseConfig::default();
        let discovered = [found(
            Ecosystem::Npm,
            pkg("a", "1.0.0", "package.json"),
            Some("npm run build"),
        )];
        for (hook, built) in [
            (r#""prepack": "npm run build""#, true),
            (r#""prepublishOnly": "npm test && pnpm build""#, true),
            (r#""prepare": "tsc -p .""#, true),
            (r#""prepare": "husky""#, false),
            (r#""prepack": "npm run build-docs""#, false),
            // npm no longer runs this one on publish.
            (r#""prepublish": "npm run build""#, false),
        ] {
            std::fs::write(
                tmp.path().join("package.json"),
                format!(r#"{{ "scripts": {{ "build": "tsc -p .", {hook} }} }}"#),
            )
            .unwrap();
            for block in [true, false] {
                config.packages.clear();
                if block {
                    config.packages.push(entry("a", Ecosystem::Npm));
                }
                let report = audit(&config, &discovered, tmp.path());
                assert_eq!(
                    !report.has_errors(),
                    built,
                    "{hook}, block {block}: {report:?}"
                );
            }
        }
    }

    #[test]
    fn empty_ignore_paths_of_an_unreleased_package_are_not_mentioned() {
        let mut config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            skip_publish: vec!["internal".to_string()],
            packages: vec![entry("lib", Ecosystem::Cargo)],
            ..ReleaseConfig::default()
        };
        for name in ["internal", "gone", "lib"] {
            config
                .publish
                .ignore_paths
                .insert(name.to_string(), Vec::new());
        }
        let discovered = ["internal", "lib"].map(|name| {
            found(
                Ecosystem::Cargo,
                pkg(name, "1.0.0", &format!("crates/{name}/Cargo.toml")),
                None,
            )
        });
        let report = audit(&config, &discovered, Path::new("/repo"));
        let finding = report
            .findings
            .iter()
            .find(|f| f.code == "empty-ignore-paths")
            .unwrap();
        assert!(finding.message.contains("1 package(s)"), "{finding:?}");
        assert!(finding.message.contains(": lib."), "{finding:?}");
    }

    #[test]
    fn a_misspelled_setting_is_reported_wherever_it_sits() {
        let mut findings = Vec::new();
        let good = "adapters = [\"npm\"]\ntag_format = \"v{version}\"\n\
                    [[package]]\nname = \"a\"\nadapter = \"npm\"\nmode = \"publish\"\nattest = true\n\
                    [[package.setup]]\nrun = [\"x\"]\n";
        unknown_settings(good, &mut findings);
        assert_eq!(findings, []);

        let bad = good
            .replace(
                "tag_format",
                "changlog_strategy = \"generated\"\ntag_format",
            )
            .replace("attest", "atest")
            .replace("run =", "runs =");
        unknown_settings(&bad, &mut findings);
        assert_eq!(findings.len(), 1);
        for key in ["changlog_strategy", "atest", "runs"] {
            assert!(findings[0].message.contains(key), "{key}: {findings:?}");
        }
    }

    #[test]
    fn the_json_report_carries_the_same_verdict_and_findings() {
        let parse = |findings| -> serde_json::Value {
            serde_json::from_str(&render_json(&Report { findings })).unwrap()
        };
        let clean = parse(vec![Finding::new(Severity::Suggestion, "tip", "x")]);
        assert_eq!(clean["healthy"], true);
        assert_eq!(clean["suggestions"], 1);

        let broken = parse(vec![
            Finding::new(Severity::Error, "bad", "say \"no\"")
                .about("@x/a")
                .fix("do it"),
            Finding::new(Severity::Warning, "odd", "y"),
        ]);
        assert_eq!(broken["healthy"], false);
        assert_eq!(
            (&broken["errors"], &broken["warnings"]),
            (&1.into(), &1.into())
        );
        assert_eq!(
            broken["findings"][0],
            serde_json::json!({ "severity": "error", "code": "bad", "package": "@x/a",
                "message": "say \"no\"", "fix": "do it" })
        );
        assert!(broken["findings"][1]["fix"].is_null());
    }

    #[test]
    fn registry_login_findings_follow_the_trusted_setting() {
        let tmp = tempfile::tempdir().unwrap();
        let workflows = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows).unwrap();
        let manifest = tmp.path().join("package.json");
        std::fs::write(&manifest, r#"{ "name": "a" }"#).unwrap();
        let discovered = [found(
            Ecosystem::Npm,
            pkg("a", "1.0.0", "package.json"),
            None,
        )];
        let mut config = ReleaseConfig {
            adapters: vec![Ecosystem::Npm],
            packages: vec![entry("a", Ecosystem::Npm)],
            ..ReleaseConfig::default()
        };
        let login = |config: &ReleaseConfig| -> Vec<&'static str> {
            let codes = [
                "token-publishing",
                "trusted-publishing-inactive",
                "missing-repository",
            ];
            let report = audit(config, &discovered, tmp.path());
            let mut hit: Vec<_> = report.findings.iter().map(|f| f.code).collect();
            hit.retain(|code| codes.contains(code));
            hit
        };
        let render = |config: &ReleaseConfig| {
            let text = crate::init::render_workflow_for_root(config, tmp.path());
            std::fs::write(workflows.join("release.yml"), text).unwrap();
        };
        render(&config);
        assert_eq!(login(&config), ["token-publishing"]);

        config.publish.trusted = true;
        assert_eq!(
            login(&config),
            ["missing-repository", "trusted-publishing-inactive"]
        );
        render(&config);
        std::fs::write(&manifest, r#"{ "name": "a", "repository": "github:o/r" }"#).unwrap();
        assert_eq!(login(&config), [""; 0]);

        // Nothing goes to a registry, so there is no login to talk about.
        config.publish.trusted = false;
        config.packages[0].mode = Mode::BuildOnly;
        config.packages[0].adapter = Ecosystem::Cargo;
        assert_eq!(login(&config), [""; 0]);
    }

    #[test]
    fn a_repo_where_nothing_runs_publish_is_not_healthy() {
        let tmp = tempfile::tempdir().unwrap();
        let workflows = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows).unwrap();
        std::fs::write(workflows.join("ci.yml"), "run: cargo test\n").unwrap();
        let config = ReleaseConfig {
            packages: vec![entry("a", Ecosystem::Cargo)],
            ..ReleaseConfig::default()
        };
        let discovered = [found(
            Ecosystem::Cargo,
            pkg("a", "1.0.0", "Cargo.toml"),
            None,
        )];
        let missing = || {
            codes(&audit(&config, &discovered, tmp.path()), Severity::Warning)
                .contains(&"missing-workflow")
        };
        assert!(missing());
        // Any workflow that publishes will do, not only the generated one.
        std::fs::write(workflows.join("ship.yaml"), "run: release publish\n").unwrap();
        assert!(!missing());
    }

    #[test]
    fn flags_a_stale_block_and_a_matrix_with_no_targets() {
        let config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            adapters: vec![Ecosystem::Cargo],
            packages: vec![
                PackageEntry {
                    matrix: true,
                    mode: Mode::BuildOnly,
                    ..entry("esrun", Ecosystem::Cargo)
                },
                entry("@x/gone", Ecosystem::Npm),
            ],
            ..ReleaseConfig::default()
        };
        let discovered = vec![found(
            Ecosystem::Cargo,
            pkg("esrun", "0.24.0", "crates/cli/Cargo.toml"),
            None,
        )];

        let report = audit(&config, &discovered, Path::new("/repo"));
        assert!(
            codes(&report, Severity::Error).contains(&"stale-package-block"),
            "{report:?}"
        );
        assert!(
            codes(&report, Severity::Warning).contains(&"matrix-without-targets"),
            "{report:?}"
        );
    }

    #[test]
    fn a_lockstep_group_sharing_one_changelog_is_not_a_warning() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("CHANGELOG.md"), "# Changelog\n").unwrap();

        let config = ReleaseConfig {
            tag_format: "v{version}".to_string(),
            changelog_scope: ChangelogScope::Root,
            packages: vec![entry("a", Ecosystem::Cargo), entry("b", Ecosystem::Cargo)],
            ..ReleaseConfig::default()
        };
        // One workspace version across both: sharing the root changelog is the whole point.
        let lockstep = vec![
            found(
                Ecosystem::Cargo,
                pkg("a", "0.24.0", "crates/a/Cargo.toml"),
                None,
            ),
            found(
                Ecosystem::Cargo,
                pkg("b", "0.24.0", "crates/b/Cargo.toml"),
                None,
            ),
        ];
        let report = audit(&config, &lockstep, tmp.path());
        assert!(
            !codes(&report, Severity::Warning).contains(&"shared-changelog"),
            "{report:?}"
        );

        // Different versions in one file is the case worth flagging.
        let independent = vec![
            found(
                Ecosystem::Cargo,
                pkg("a", "0.24.0", "crates/a/Cargo.toml"),
                None,
            ),
            found(
                Ecosystem::Npm,
                pkg("b", "0.0.1", "packages/b/package.json"),
                None,
            ),
        ];
        let report = audit(&config, &independent, tmp.path());
        assert!(
            codes(&report, Severity::Warning).contains(&"shared-changelog"),
            "{report:?}"
        );
    }

    #[test]
    fn suggests_supply_chain_settings_for_build_only_assets() {
        let config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            packages: vec![PackageEntry {
                mode: Mode::BuildOnly,
                matrix: true,
                targets: vec![Target {
                    name: "linux".to_string(),
                    arch: "x86_64".to_string(),
                    ..Target::default()
                }],
                ..entry("esrun", Ecosystem::Cargo)
            }],
            ..ReleaseConfig::default()
        };
        let discovered = vec![found(
            Ecosystem::Cargo,
            pkg("esrun", "0.24.0", "crates/cli/Cargo.toml"),
            None,
        )];

        let report = audit(&config, &discovered, Path::new("/repo"));
        let suggestions = codes(&report, Severity::Suggestion);
        assert!(suggestions.contains(&"no-checksums"), "{report:?}");
        assert!(suggestions.contains(&"no-attestation"), "{report:?}");
    }

    #[test]
    fn flags_a_pin_too_old_to_be_honoured_by_its_own_installer() {
        let config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            otf_release_version: Some("v0.25.0".to_string()),
            ..ReleaseConfig::default()
        };
        let report = audit(&config, &[], Path::new("/repo"));
        let finding = report
            .findings
            .iter()
            .find(|f| f.code == "inert-tool-pin")
            .expect("a pin the installer ignores must be an error");
        assert_eq!(finding.severity, Severity::Error);

        // A pin from the era that reads the env var is honoured; at most it is merely behind.
        let honoured = ReleaseConfig {
            otf_release_version: Some("v0.26.0".to_string()),
            ..config.clone()
        };
        let report = audit(&honoured, &[], Path::new("/repo"));
        assert!(
            !codes(&report, Severity::Error).contains(&"inert-tool-pin"),
            "{report:?}"
        );
        assert!(
            codes(&report, Severity::Suggestion).contains(&"old-tool-pin"),
            "{report:?}"
        );

        // No pin at all is the default and says nothing.
        let unpinned = ReleaseConfig {
            otf_release_version: None,
            ..config
        };
        let report = audit(&unpinned, &[], Path::new("/repo"));
        assert!(
            !report.findings.iter().any(|f| f.code.ends_with("tool-pin")),
            "{report:?}"
        );
    }

    #[test]
    fn a_healthy_setup_reports_facts_and_nothing_else() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("packages/driver")).unwrap();
        std::fs::write(
            tmp.path().join("packages/driver/CHANGELOG.md"),
            "# Changelog\n\n## [Unreleased]\n",
        )
        .unwrap();

        let config = ReleaseConfig {
            tag_format: "{name}@{version}".to_string(),
            adapters: vec![Ecosystem::Npm],
            changelog_scope: ChangelogScope::Package,
            packages: vec![PackageEntry {
                command: "npm run build".to_string(),
                ..entry("@x/driver", Ecosystem::Npm)
            }],
            ..ReleaseConfig::default()
        };
        let discovered = vec![found(
            Ecosystem::Npm,
            pkg("@x/driver", "0.0.1", "packages/driver/package.json"),
            Some("npm run build"),
        )];

        let workflows = tmp.path().join(".github/workflows");
        std::fs::create_dir_all(&workflows).unwrap();
        std::fs::write(
            workflows.join("release.yml"),
            crate::init::render_workflow_for_root(&config, tmp.path()),
        )
        .unwrap();

        let report = audit(&config, &discovered, tmp.path());
        assert!(!report.has_errors(), "{report:?}");
        assert_eq!(report.count(Severity::Warning), 0, "{report:?}");
        let rendered = render(&report);
        assert!(
            rendered.contains("Release setup looks healthy."),
            "{rendered}"
        );
        assert!(
            rendered.contains("@x/driver 0.0.1 → @x/driver@0.0.1"),
            "{rendered}"
        );
    }
}

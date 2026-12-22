//! The `publish` command — non-interactive, run in **CI**, stateless.
//!
//! Publishes changed packages in dependency order, idempotent and resumable, halting on the
//! first failure (publishing is irreversible — forward-resume only). See
//! `docs/commands/publish.md`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};

use crate::adapter::{apply_changelog_layout, Adapter};
use crate::changelog;
use crate::config::{ChangelogLayout, TagFormats, DEFAULT_TAG_FORMAT};
use crate::forge::{Forge, GhForge};
use crate::git::{GitOps, GitRepo};
use crate::graph::Graph;
use crate::ui;

/// Options for a `publish` run.
#[derive(Debug, Clone)]
pub struct PublishOptions {
    /// Restrict the run to one package, leaving all other pending packages untouched.
    pub package: Option<String>,
    /// Packages owned by separate package-local pipelines.
    pub exclude_packages: Vec<String>,
    /// Root of the staged-artifact tree (`.artifacts/`), if the workflow staged binaries.
    pub artifacts_dir: Option<PathBuf>,
    /// Resolve the plan and print it, but do not publish or push tags.
    pub dry_run: bool,
    /// Git tag formats for releases: the repo's format plus any per-package overrides.
    pub tags: TagFormats,
    /// Package names to skip — `build-only` packages from `release.toml`. They ship via the
    /// GitHub Release the workflow creates, never through a registry, so `publish` leaves them
    /// alone even though their manifests look publishable.
    pub skip: Vec<String>,
    /// Matrix (`matrix = true`) publish-mode package names. Each ships per-platform binaries staged
    /// under `--artifacts-dir`, so publishing one without its staged tree would put a binary-less,
    /// broken package on the registry. This is the invariant that replaced the old `private:true`
    /// guard: such a package is published **only** when its staged binaries are present.
    pub require_staged: Vec<String>,
    /// Configured changelog layout: scope plus any per-package overrides.
    pub changelog: ChangelogLayout,
    /// Whether a published version also gets a git tag and a GitHub Release.
    ///
    /// True for a real release. False for `snapshot`, which publishes one version per commit on
    /// `main`: tagging those would write a tag per commit, and — because snapshot versions are
    /// built from the manifest's version core — those tags match the repo's configured
    /// `tag_format`. `last_tag` would then read a snapshot as a package's release baseline, which
    /// silently zeroes `commit_count_since` and takes the package out of every future release.
    /// A snapshot is addressable by its registry version, which already carries the commit hash.
    pub tag_releases: bool,
    /// Publish only versions with a dated `## [version]` changelog section, which only `version`
    /// writes. A crate merged to `main` at `0.1.0` straight from `cargo new` — or a version edited
    /// by hand — has none, and is held back instead of shipping as a side effect of the merge.
    /// False for `snapshot`, whose per-commit versions never get a changelog section.
    pub require_release_section: bool,
}

/// Wire up the real git/forge and run the flow.
pub fn run(
    adapter: &dyn Adapter,
    root: &Path,
    opts: &PublishOptions,
    hooks: &crate::config::Hooks,
) -> Result<()> {
    run_many(&[adapter], root, opts, hooks)
}

impl Default for PublishOptions {
    fn default() -> Self {
        Self {
            package: None,
            exclude_packages: Vec::new(),
            artifacts_dir: None,
            dry_run: false,
            tags: TagFormats::global(DEFAULT_TAG_FORMAT),
            skip: Vec::new(),
            require_staged: Vec::new(),
            changelog: ChangelogLayout::default(),
            tag_releases: true,
            require_release_section: true,
        }
    }
}

/// Wire up the real git/forge and run the flow across every enabled adapter.
pub fn run_many(
    adapters: &[&dyn Adapter],
    root: &Path,
    opts: &PublishOptions,
    hooks: &crate::config::Hooks,
) -> Result<()> {
    let repo = GitRepo::new(root);
    let forge = GhForge::new(root);
    let hook_runner = crate::hooks::ShHookRunner;
    orchestrate_many(adapters, &repo, &forge, root, opts, hooks, &hook_runner)
}

/// The testable core of the publish flow:
/// discover → filter (publishable & not already published) → topo sort →
/// for each: resolve links → publish → tag → optional release. Halt on first failure.
pub fn orchestrate(
    adapter: &dyn Adapter,
    git: &dyn GitOps,
    forge: &dyn Forge,
    root: &Path,
    opts: &PublishOptions,
    hooks: &crate::config::Hooks,
    hook_runner: &dyn crate::hooks::HookRunner,
) -> Result<()> {
    orchestrate_many(&[adapter], git, forge, root, opts, hooks, hook_runner)
}

struct AdapterPublish<'a> {
    adapter: &'a dyn Adapter,
    pending: Vec<Pending>,
}

/// One package still needing work: it is either not yet on the registry, or it published on a
/// previous run but its tag/GitHub Release was never created (a partial-failure resume).
struct Pending {
    pkg: crate::adapter::Pkg,
    tag: String,
    /// `false` when the registry already has this version — only the tag/release are missing, so
    /// the registry publish is skipped to avoid a "version already published" error on resume.
    needs_publish: bool,
}

/// A package whose release a tag stands for. Packages versioned in lockstep can share one tag, and
/// `check` reads an existing tag as "released", so the tag must not exist before all of them ship.
struct TagMember<'a> {
    adapter: &'a dyn Adapter,
    pkg: crate::adapter::Pkg,
    tag: String,
}

/// Whether `release version` cut the version in the manifest. `0.0.0` never counts: it means no
/// version was chosen yet, whatever the changelog says, and a registry never takes a version back.
fn was_cut(pkg: &crate::adapter::Pkg) -> Result<bool> {
    Ok(pkg.version != crate::check::UNRELEASED_VERSION
        && changelog::has_release_section(&pkg.changelog_path, &pkg.version)?)
}

/// Packages other than `name` that `tag` also stands for and that have not shipped yet. A package
/// this run handles is answered by `shipped`; one left to another job (`--package`) is looked up at
/// its registry, so the job that ships last writes the tag.
#[allow(clippy::too_many_arguments)]
fn waiting_on(
    members: &[TagMember],
    shipped: &HashSet<String>,
    held_back: &HashSet<String>,
    in_run: &HashSet<String>,
    tag: &str,
    name: &str,
    require_release_section: bool,
) -> Result<Vec<String>> {
    let mut waiting = Vec::new();
    for member in members {
        let pkg = &member.pkg;
        if member.tag != tag
            || pkg.name == name
            || shipped.contains(&pkg.name)
            || held_back.contains(&pkg.name)
        {
            continue;
        }
        if in_run.contains(&pkg.name) {
            waiting.push(pkg.name.clone()); // still ahead in this run
            continue;
        }
        // `version` never cut it, so nothing is going to publish it and the tag must not wait.
        if require_release_section && !was_cut(pkg)? {
            continue;
        }
        if !member.adapter.is_published(pkg, &pkg.version)? {
            waiting.push(pkg.name.clone());
        }
    }
    Ok(waiting)
}

/// The testable multi-adapter publish flow. Hooks wrap the whole command once, while each adapter
/// still publishes its own package graph in dependency order.
pub fn orchestrate_many(
    adapters: &[&dyn Adapter],
    git: &dyn GitOps,
    forge: &dyn Forge,
    root: &Path,
    opts: &PublishOptions,
    hooks: &crate::config::Hooks,
    hook_runner: &dyn crate::hooks::HookRunner,
) -> Result<()> {
    let mut plans = Vec::with_capacity(adapters.len());
    let mut unversioned = Vec::new();
    let mut members: Vec<TagMember> = Vec::new();
    let mut shipped: HashSet<String> = HashSet::new();
    let mut held_back: HashSet<String> = HashSet::new();
    // Packages another job published, kept with the index of their adapter's plan.
    let mut left_to_others: Vec<(usize, Pending)> = Vec::new();

    for adapter in adapters {
        // Build the graph from *every* discovered package so internal dependency edges always
        // resolve — including edges pointing at a package this run won't publish (`--package` /
        // `--exclude-package`). Filtering the package set before `Graph::build` would drop that node
        // and make a dependent's edge look like an "unknown internal package"; instead the excluded
        // package stays a known, resolvable node and is simply skipped below when choosing what to
        // publish. An excluded/pinned dependency then resolves normally and its dependent publishes
        // with the dep intact.
        let mut packages = adapter.discover_packages()?;
        apply_changelog_layout(root, &opts.changelog, &mut packages);
        let graph = Graph::build(&packages)?;

        // Dependencies before dependents; keep publishable packages that still need any work and
        // that this run is actually publishing.
        let mut pending = Vec::new();
        for pkg in graph.topo_order()? {
            if !pkg.publishable {
                continue; // private apps are never published
            }
            if opts.skip.iter().any(|n| n == &pkg.name) {
                continue; // build-only: ships via GitHub Release, not a registry
            }
            let tag = opts.tags.tag_for(&pkg.name, &pkg.version)?;
            if !adapter.release_tag_marks_published() {
                members.push(TagMember {
                    adapter: *adapter,
                    pkg: pkg.clone(),
                    tag: tag.clone(),
                });
            }
            if let Some(name) = &opts.package {
                if &pkg.name != name {
                    continue; // `--package`: this run publishes only the named package
                }
            }
            if opts.exclude_packages.contains(&pkg.name) {
                // Owned by a separate package-local pipeline; in the graph, not published here.
                if opts.tag_releases
                    && !adapter.release_tag_marks_published()
                    && !git.tag_exists(&tag)?
                    && adapter.is_published(pkg, &pkg.version)?
                {
                    shipped.insert(pkg.name.clone());
                    left_to_others.push((
                        plans.len(),
                        Pending {
                            pkg: pkg.clone(),
                            tag,
                            needs_publish: false,
                        },
                    ));
                }
                continue;
            }
            let published = adapter.is_published(pkg, &pkg.version)?;
            if published {
                shipped.insert(pkg.name.clone());
            }
            // A package is fully shipped only when the registry has it AND its tag exists. If it
            // published on an earlier run but the tag/release step failed, it is reprocessed so
            // the missing tag and GitHub Release get created — without re-publishing the version.
            // When this run writes no tags, the registry is the whole answer.
            let tagged = !opts.tag_releases || git.tag_exists(&tag)?;
            if published && tagged {
                continue;
            }
            if opts.require_release_section && !was_cut(pkg)? {
                unversioned.push(format!("{}@{}", pkg.name, pkg.version));
                held_back.insert(pkg.name.clone());
                continue;
            }
            pending.push(Pending {
                pkg: pkg.clone(),
                tag,
                needs_publish: !published,
            });
        }

        plans.push(AdapterPublish {
            adapter: *adapter,
            pending,
        });
    }

    if !unversioned.is_empty() {
        ui::warn(
            "Not released: still at 0.0.0, or no dated changelog section, so `release version` \
             never cut it.",
        );
        for name in &unversioned {
            ui::detail(name);
        }
        ui::detail("run `release version` and merge its PR to release these");
    }

    // Jobs that ship packages of one shared tag side by side can each find the other's version not
    // yet visible, and both leave the tag. The run that publishes the rest comes after them, so it
    // finishes the tag. A tag of a package's own is its own job's to write.
    for (plan, pending) in left_to_others {
        if members.iter().filter(|m| m.tag == pending.tag).count() > 1 {
            plans[plan].pending.push(pending);
        }
    }

    let in_run: HashSet<String> = plans
        .iter()
        .flat_map(|plan| plan.pending.iter().map(|p| p.pkg.name.clone()))
        .collect();
    let has_work = plans.iter().any(|plan| !plan.pending.is_empty());

    if !has_work {
        ui::info("Nothing to publish: every package is already published and tagged.");
        return Ok(());
    }

    if opts.dry_run {
        ui::info("Would publish (in dependency order):");
        for plan in &plans {
            for p in &plan.pending {
                if p.needs_publish {
                    ui::detail(&format!("{}@{}", p.pkg.name, p.pkg.version));
                } else {
                    ui::detail(&format!(
                        "{}@{} (already published — tag/release only)",
                        p.pkg.name, p.pkg.version
                    ));
                }
            }
        }
        return Ok(());
    }

    if !hooks.pre_publish.is_empty() {
        hook_runner.run_hooks(root, &hooks.pre_publish)?;
    }

    let mut untagged: Vec<(String, Vec<String>)> = Vec::new();
    for plan in plans {
        for p in plan.pending {
            if p.needs_publish {
                plan.adapter.resolve_workspace_links(&p.pkg)?;

                // Attach staged binaries only if their directory actually exists on disk.
                let staged = opts
                    .artifacts_dir
                    .as_ref()
                    .map(|dir| dir.join(&p.pkg.name))
                    .filter(|path| path.exists());

                // A matrix package must never be published without its per-platform binaries —
                // doing so ships a package whose install-time resolver finds nothing. Fail loudly
                // instead, so a missing build artifact can't silently produce a broken release.
                if opts.require_staged.iter().any(|n| n == &p.pkg.name) && staged.is_none() {
                    bail!(
                        "{}: matrix package has no staged binaries under --artifacts-dir; refusing \
                         to publish it binary-less",
                        p.pkg.name
                    );
                }

                plan.adapter.publish(&p.pkg, staged.as_deref())?; // halt on failure (no rollback)
                shipped.insert(p.pkg.name.clone());
            }

            // A shared tag waits for the last package it stands for. Written after the first, it
            // told `check` the release was done, so when a later package failed no new run would
            // ever publish it.
            if opts.tag_releases
                && !plan.adapter.release_tag_marks_published()
                && !git.tag_exists(&p.tag)?
            {
                let waiting = waiting_on(
                    &members,
                    &shipped,
                    &held_back,
                    &in_run,
                    &p.tag,
                    &p.pkg.name,
                    opts.require_release_section,
                )?;
                if !waiting.is_empty() {
                    if p.needs_publish {
                        ui::ok(&format!("Published {}@{}", p.pkg.name, p.pkg.version));
                    }
                    untagged.retain(|(tag, _)| tag != &p.tag);
                    untagged.push((p.tag, waiting));
                    continue;
                }
                untagged.retain(|(tag, _)| tag != &p.tag);
            }

            // Tag + release are idempotent so a forward-resume after a mid-package failure fills
            // in whatever is missing instead of skipping the package and stranding the release.
            if opts.tag_releases {
                if !git.tag_exists(&p.tag)? {
                    git.create_tag(&p.tag)?;
                }
                git.push_tag(&p.tag)?;

                if let Some(notes) =
                    changelog::dated_section_notes(&p.pkg.changelog_path, &p.pkg.version)?
                {
                    if !forge.release_exists(&p.tag)? {
                        forge.create_release(&p.tag, &p.tag, &notes)?;
                    }
                }
            }

            match (p.needs_publish, opts.tag_releases) {
                (true, true) => ui::ok(&format!("Published {}", p.tag)),
                (true, false) => {
                    ui::ok(&format!("Published {}@{}", p.pkg.name, p.pkg.version));
                }
                (false, true) => ui::ok(&format!("Tagged {} (already published)", p.tag)),
                (false, false) => {}
            }
        }
    }

    for (tag, waiting) in untagged {
        ui::warn(&format!(
            "Tag {tag} was not created: it also stands for {}, not published yet.",
            waiting.join(", ")
        ));
        ui::detail("the run that publishes the last of them creates the tag and GitHub Release");
    }

    if !hooks.post_publish.is_empty() {
        hook_runner.run_hooks(root, &hooks.post_publish)?;
    }

    Ok(())
}

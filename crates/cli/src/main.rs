//! `release` — the CLI entry point.
//!
//! Wires command-line arguments to the orchestration in `opentf-release-core`. There is **no
//! `--adapter` flag**: which ecosystems are active is read from `release.toml` (written by
//! `init`), the committed source of truth. `init` is interactive and creates that file.

use std::path::PathBuf;
use std::process::ExitCode;

use anstyle::Effects;
use anyhow::Result;
use clap::{Parser, Subcommand};

use otf_release_adapters::generic::{GenericAdapter, GenericPkg};
use otf_release_adapters::npm::NpmAdapter;
use otf_release_core::adapter::Adapter;
use otf_release_core::config::{Discovery, Ecosystem, ReleaseConfig, DEFAULT_VERSION_FIELD};
use otf_release_core::init::AdapterFactory;
use otf_release_core::ui;
use otf_release_core::{init, publish, upgrade, version};

mod self_update;
mod trust;

/// Builds the concrete ecosystem adapters from `opentf-release-adapters`. The generic adapter is
/// configured from `release.toml`'s generic `[[package]]` entries.
struct CliAdapterFactory {
    root: PathBuf,
    generic: Vec<GenericPkg>,
    /// `release.toml`'s `[discovery]` table — where an ecosystem's packages live when the repo
    /// does not declare that itself. Empty for `init`, which settles it mid-run and then goes
    /// through [`AdapterFactory::make_with_discovery`].
    discovery: Discovery,
    /// Packages whose `[[package]]` block sets `provenance = true`.
    provenance: Vec<String>,
}

impl CliAdapterFactory {
    fn npm(&self, discovery: &Discovery) -> Box<dyn Adapter> {
        Box::new(
            NpmAdapter::new(self.root.clone())
                .with_packages(discovery.npm.clone())
                .with_provenance(self.provenance.clone()),
        )
    }
}

impl AdapterFactory for CliAdapterFactory {
    fn make(&self, ecosystem: Ecosystem) -> Box<dyn Adapter> {
        match ecosystem {
            Ecosystem::Npm => self.npm(&self.discovery),
            Ecosystem::Cargo => Box::new(otf_release_adapters::cargo::CargoAdapter::new(
                self.root.clone(),
            )),
            Ecosystem::Jsr => Box::new(otf_release_adapters::jsr::JsrAdapter::new(
                self.root.clone(),
            )),
            Ecosystem::Generic => {
                Box::new(GenericAdapter::new(self.root.clone(), self.generic.clone()))
            }
        }
    }

    fn make_with_discovery(&self, ecosystem: Ecosystem, discovery: &Discovery) -> Box<dyn Adapter> {
        match ecosystem {
            Ecosystem::Npm => self.npm(discovery),
            other => self.make(other),
        }
    }

    fn discovery_notes(&self, ecosystem: Ecosystem, discovery: &Discovery) -> Result<Vec<String>> {
        match ecosystem {
            Ecosystem::Npm => {
                let adapter =
                    NpmAdapter::new(self.root.clone()).with_packages(discovery.npm.clone());
                Ok(adapter
                    .skipped_workspace_manifests()?
                    .into_iter()
                    .map(|skipped| {
                        let path = skipped
                            .path
                            .strip_prefix(&self.root)
                            .unwrap_or(&skipped.path)
                            .display();
                        format!("Skipped npm workspace manifest {path}: {}", skipped.reason)
                    })
                    .collect())
            }
            _ => Ok(Vec::new()),
        }
    }
}

/// Translate the generic `[[package]]` entries of a config into adapter inputs.
fn generic_pkgs(config: &ReleaseConfig) -> Vec<GenericPkg> {
    let tags = config.tag_formats();
    config
        .packages
        .iter()
        .filter(|p| p.adapter == Ecosystem::Generic)
        .filter_map(|p| {
            p.manifest.as_ref().map(|manifest| GenericPkg {
                name: p.name.clone(),
                manifest: manifest.into(),
                version_field: p
                    .version_field
                    .clone()
                    .unwrap_or_else(|| DEFAULT_VERSION_FIELD.to_string()),
                publish: p.publish.clone(),
                tag_format: tags.for_package(&p.name).to_string(),
            })
        })
        .collect()
}

/// Curated-changelog, manual-bump release CLI for polyglot monorepos.
#[derive(Debug, Parser)]
#[command(name = "release", version, about)]
struct Cli {
    /// Workspace root (defaults to the current directory).
    #[arg(long, global = true)]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Interactive, local: pick bumps, cascade, and open a release PR. Never touches `main`.
    Version {
        /// Compute and print the plan, but write nothing.
        #[arg(long)]
        dry_run: bool,
        /// Leave a package out of this release entirely. Repeatable.
        #[arg(long = "exclude-package")]
        exclude_packages: Vec<String>,
    },
    /// CI gate: print `true` if any configured package has an untagged version to release, else
    /// `false`. Drives the workflow's `check-release` job so a non-release push skips the build.
    Check {
        /// Check only this package instead of the whole repository.
        #[arg(long)]
        package: Option<String>,
        /// Exclude a package owned by its own package-local pipeline.
        #[arg(long = "exclude-package")]
        exclude_packages: Vec<String>,
    },
    /// Non-interactive, CI: publish changed packages in dependency order. Idempotent.
    Publish {
        /// Publish only this package. Other pending packages are left untouched.
        #[arg(long)]
        package: Option<String>,
        /// Leave this package for its own package-local publish job.
        #[arg(long = "exclude-package")]
        exclude_packages: Vec<String>,
        /// Directory of staged binary artifacts (`.artifacts/`).
        #[arg(long)]
        artifacts_dir: Option<PathBuf>,
        /// Resolve the plan and print it, but do not publish.
        #[arg(long)]
        dry_run: bool,
    },
    /// Interactive setup: write `release.toml` and generate `.github/workflows/release.yml`.
    Init {
        /// Overwrite existing files without prompting.
        #[arg(long)]
        force: bool,
    },
    /// Upgrade configurations and the GitHub workflow to match the latest CLI version
    Upgrade {
        /// Overwrite existing files without prompting.
        #[arg(long)]
        force: bool,
    },
    /// Edit release.toml interactively.
    Config,
    /// Audit the release setup against what the adapters discover on disk, and report errors,
    /// warnings, suggestions, and the resolved facts. Read-only; exits non-zero on any error.
    Doctor {
        /// Exit non-zero on warnings as well as errors, for a stricter CI gate.
        #[arg(long)]
        strict: bool,
        /// Print the report as JSON. The exit code is the same.
        #[arg(long)]
        json: bool,
    },
    /// CI: print the GitHub Actions build matrix (JSON) for a matrix package from release.toml.
    Matrix {
        /// Which matrix package to emit for (required when more than one exists).
        #[arg(long)]
        package: Option<String>,
    },
    /// CI: build one matrix target and stage its binary under `.artifacts/`.
    Build {
        /// The matrix package to build.
        #[arg(long)]
        package: String,
        /// The target as `name/arch` (e.g. linux/aarch64).
        #[arg(long)]
        target: String,
        /// Skip the build command and stage an artifact an earlier step already produced (VM
        /// targets build inside the guest; only staging runs on the host).
        #[arg(long)]
        stage_only: bool,
    },
    /// CI: create a GitHub Release for a `build-only` package — read its version, build the notes,
    /// rename the staged binaries into OS/arch assets, and attach them. The build-only twin of
    /// `publish`; idempotent (skips a release that already exists).
    GithubRelease {
        /// The build-only package to release (required when more than one exists).
        #[arg(long)]
        package: Option<String>,
        /// Directory of staged binary artifacts (`.artifacts/`). Omit for a release with no assets.
        #[arg(long)]
        artifacts_dir: Option<PathBuf>,
        /// Resolve the plan and print it, but create no release.
        #[arg(long)]
        dry_run: bool,
    },
    /// Non-interactive, CI: automated ephemeral release via short git hashes.
    Snapshot {
        /// Print the versions this would publish and stop. Nothing is written.
        #[arg(long)]
        dry_run: bool,
    },
    /// Set up trusted publishing (npm, crates.io) for every package at once: turn it on, update the
    /// workflow, and register it with each registry. Safe to run again.
    Trust {
        /// Show what would be set up, and change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Include npm packages that have no version waiting to be published.
        #[arg(long)]
        all: bool,
        /// Do not ask for confirmation.
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Update release to the latest version.
    SelfUpdate,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            print_error(&err);
            ExitCode::FAILURE
        }
    }
}

/// Packages configured to publish with npm provenance.
fn provenance_names(config: &ReleaseConfig) -> Vec<String> {
    config
        .packages
        .iter()
        .filter(|p| p.provenance)
        .map(|p| p.name.clone())
        .collect()
}

fn print_error(err: &anyhow::Error) {
    // Same palette as every other line the tool prints, so an error looks like part of the
    // interface rather than a stack trace that escaped.
    let danger = ui::DANGER.effects(Effects::BOLD);
    anstream::eprintln!(
        "{} {err}",
        ui::paint(danger, &format!("{} Error:", ui::DANGER_MARK))
    );
    for cause in err.chain().skip(1) {
        anstream::eprintln!("  {}", ui::paint(ui::DIM, &format!("caused by: {cause}")));
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let root = cli.root.unwrap_or_else(|| PathBuf::from("."));
    otf_release_core::ui::install_render_config();

    match cli.command {
        // `init` is the one command that doesn't read the config — it writes it. The generic
        // adapter is never discovered here (its packages are entered interactively).
        Command::Init { force } => {
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: Vec::new(),
                // `init` has no config to read yet; it settles discovery mid-run and passes it
                // explicitly through `make_with_discovery`.
                discovery: Discovery::default(),
                provenance: Vec::new(),
            };
            init::run(&factory, &root, &init::InitOptions { force })
        }
        Command::Upgrade { force } => {
            upgrade::orchestrate(&root, &upgrade::UpgradeOptions { force })?;
            Ok(())
        }
        Command::Doctor { strict, json } => {
            let config = ReleaseConfig::load(&root)?;
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: generic_pkgs(&config),
                discovery: config.discovery.clone(),
                provenance: provenance_names(&config),
            };
            let adapters: Vec<(Ecosystem, Box<dyn Adapter>)> = config
                .adapters
                .iter()
                .map(|eco| (*eco, factory.make(*eco)))
                .collect();
            let adapter_refs: Vec<(Ecosystem, &dyn Adapter)> = adapters
                .iter()
                .map(|(eco, adapter)| (*eco, adapter.as_ref()))
                .collect();
            let report = otf_release_core::doctor::run(&adapter_refs, &root, &config)?;
            if json {
                print!("{}", otf_release_core::doctor::render_json(&report));
            } else {
                anstream::print!("{}", otf_release_core::doctor::render(&report));
            }
            // A non-zero exit makes `doctor` usable as a CI gate, not just a human report.
            let failed = report.has_errors()
                || (strict && report.count(otf_release_core::doctor::Severity::Warning) > 0);
            if failed {
                std::process::exit(1);
            }
            Ok(())
        }
        Command::Config => {
            // `config` edits an existing setup, so unlike `init` it reads the declaration that is
            // already committed and hands it to the adapters.
            let config = ReleaseConfig::load(&root)?;
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: generic_pkgs(&config),
                discovery: config.discovery.clone(),
                provenance: provenance_names(&config),
            };
            otf_release_core::config_tui::run(&root, &factory)?;
            Ok(())
        }
        Command::Matrix { package } => {
            let config = ReleaseConfig::load(&root)?;
            println!(
                "{}",
                otf_release_core::matrix::matrix_json(&config, package.as_deref())?
            );
            Ok(())
        }
        Command::Build {
            package,
            target,
            stage_only,
        } => {
            let config = ReleaseConfig::load(&root)?;
            otf_release_core::build::run(&config, &root, &package, &target, stage_only)?;
            Ok(())
        }
        Command::GithubRelease {
            package,
            artifacts_dir,
            dry_run,
        } => {
            let config = ReleaseConfig::load(&root)?;
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: generic_pkgs(&config),
                discovery: config.discovery.clone(),
                provenance: provenance_names(&config),
            };
            let adapters: Vec<Box<dyn Adapter>> = config
                .adapters
                .iter()
                .map(|eco| factory.make(*eco))
                .collect();
            let adapter_refs: Vec<&dyn Adapter> =
                adapters.iter().map(|adapter| adapter.as_ref()).collect();
            otf_release_core::github_release::run_many(
                &adapter_refs,
                &root,
                &otf_release_core::github_release::GithubReleaseOptions {
                    package,
                    artifacts_dir,
                    dry_run,
                },
                &config,
            )?;
            Ok(())
        }
        Command::Snapshot { dry_run } => {
            let config = ReleaseConfig::load(&root)?;
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: generic_pkgs(&config),
                discovery: config.discovery.clone(),
                provenance: provenance_names(&config),
            };
            for eco in &config.adapters {
                let adapter = factory.make(*eco);
                otf_release_core::snapshot::run(
                    adapter.as_ref(),
                    &root,
                    &config,
                    &otf_release_core::snapshot::SnapshotOptions { dry_run },
                )?;
            }
            Ok(())
        }
        Command::Trust { dry_run, all, yes } => {
            let config = ReleaseConfig::load(&root)?;
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: generic_pkgs(&config),
                discovery: config.discovery.clone(),
                provenance: provenance_names(&config),
            };
            let skip = config.build_only_names();
            let mut packages = Vec::new();
            for ecosystem in [Ecosystem::Npm, Ecosystem::Cargo] {
                if config.adapters.contains(&ecosystem) {
                    let found = factory.make(ecosystem).discover_packages()?;
                    packages.extend(
                        found
                            .into_iter()
                            .filter(|pkg| pkg.publishable && !skip.contains(&pkg.name))
                            .map(|pkg| (ecosystem, pkg)),
                    );
                }
            }
            trust::run(
                &root,
                config,
                packages,
                &trust::Options { dry_run, all, yes },
            )
        }
        Command::SelfUpdate => {
            self_update::run()?;
            Ok(())
        }

        // Every other command reads `release.toml` and acts on each enabled ecosystem.
        Command::Version {
            dry_run,
            exclude_packages,
        } => {
            let config = ReleaseConfig::load(&root)?;
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: generic_pkgs(&config),
                discovery: config.discovery.clone(),
                provenance: provenance_names(&config),
            };
            let opts = version::VersionOptions {
                dry_run,
                skip_pr: false,
                exclude_packages,
            };
            let adapters: Vec<Box<dyn Adapter>> = config
                .adapters
                .iter()
                .map(|eco| factory.make(*eco))
                .collect();
            let adapter_refs: Vec<&dyn Adapter> =
                adapters.iter().map(|adapter| adapter.as_ref()).collect();
            version::run_many(&adapter_refs, &root, &opts, &config)?;
            Ok(())
        }

        Command::Check {
            package,
            exclude_packages,
        } => {
            let config = ReleaseConfig::load(&root)?;
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: generic_pkgs(&config),
                discovery: config.discovery.clone(),
                provenance: provenance_names(&config),
            };
            let adapters: Vec<Box<dyn Adapter>> = config
                .adapters
                .iter()
                .map(|eco| factory.make(*eco))
                .collect();
            let adapter_refs: Vec<&dyn Adapter> =
                adapters.iter().map(|adapter| adapter.as_ref()).collect();
            let should_release = otf_release_core::check::run_many_for_package(
                &adapter_refs,
                &root,
                &config,
                package.as_deref(),
                &exclude_packages,
            )?;
            println!("{should_release}");
            Ok(())
        }

        Command::Publish {
            package,
            exclude_packages,
            artifacts_dir,
            dry_run,
        } => {
            let config = ReleaseConfig::load(&root)?;
            let factory = CliAdapterFactory {
                root: root.clone(),
                generic: generic_pkgs(&config),
                discovery: config.discovery.clone(),
                provenance: provenance_names(&config),
            };
            // build-only packages ship via the GitHub Release the workflow creates, never a
            // registry — so `publish` skips them.
            let skip = config.build_only_names();
            // matrix packages must have their per-platform binaries staged before they publish.
            let require_staged = config.matrix_publish_names();
            let adapters: Vec<Box<dyn Adapter>> = config
                .adapters
                .iter()
                .map(|eco| factory.make(*eco))
                .collect();
            let adapter_refs: Vec<&dyn Adapter> =
                adapters.iter().map(|adapter| adapter.as_ref()).collect();
            publish::run_many(
                &adapter_refs,
                &root,
                &publish::PublishOptions {
                    artifacts_dir,
                    dry_run,
                    tags: config.tag_formats(),
                    skip,
                    require_staged,
                    changelog: config.changelog_layout(),
                    package,
                    exclude_packages,
                    tag_releases: true,
                    require_release_section: true,
                },
                &config.hooks,
            )?;
            Ok(())
        }
    }
}

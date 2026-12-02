//! # opentf-release-core
//!
//! Ecosystem-agnostic release orchestration. This crate knows nothing about npm,
//! cargo, or any other registry — it only talks to an [`adapter::Adapter`].
//!
//! The flow is split across modules that mirror the CLI:
//!
//! - [`adapter`]  — the [`adapter::Adapter`] trait + shared domain types ([`adapter::Pkg`], [`adapter::Bump`], …).
//! - [`config`]   — `release.toml`, the committed source of truth ([`config::ReleaseConfig`]).
//! - [`graph`]    — internal dependency graph, topological sort, and the bump cascade engine.
//! - [`changelog`]— Keep a Changelog parser/rewriter (`[Unreleased]` → dated section).
//! - [`preflight`]— strict tag/changelog compliance gate (all-or-nothing).
//! - [`doctor`]   — read-only audit of the release setup (errors, warnings, suggestions).
//! - [`summary`]  — confirmation / dry-run rendering.
//! - [`version`]  — the interactive `version` command (local; produces a release PR).
//! - [`publish`]  — the non-interactive `publish` command (CI; stateless, resumable).
//! - [`init`]     — the interactive `release.yml` generator.
//! - [`stamp`]    — the hash stamped on a generated `release.yml`, so hand edits are reported.
//!
//! See `docs/` at the repo root for the full design.

pub mod actions;
pub mod adapter;
pub mod build;
pub mod changelog;
pub mod check;
pub mod config;
pub mod config_tui;
pub mod date;
pub mod discover;
pub mod doctor;
pub mod forge;
pub mod git;
pub mod github_release;
pub mod graph;
pub mod hooks;
pub mod init;
pub mod matrix;
pub mod preflight;
pub mod prompt;
pub mod publish;
pub mod review;
pub mod snapshot;
pub mod stamp;
pub mod summary;
pub mod ui;
pub mod upgrade;
pub mod version;

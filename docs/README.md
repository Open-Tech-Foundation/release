# OTF Release — Documentation

Reference documentation for `release`, the manual-bump, changelog-aware release CLI for
polyglot monorepos.

> **Status:** The implemented command surface includes `init`, `version`, `check`, `publish`,
> `matrix`, `build`, `github-release`, `snapshot`, `config`, `upgrade`, and `self-update`. The
> implemented adapters are **npm**, **cargo**, **jsr**, and **generic**. GitHub is the only fully
> implemented forge provider.

## Start here

- **New to the tool?** Read the root [`README.md`](../README.md) for the elevator pitch, then
  [`architecture.md`](./architecture.md).
- **Setting up a repo?** [`commands/init.md`](./commands/init.md) → [`configuration.md`](./configuration.md) → [`ci-workflow.md`](./ci-workflow.md).
- **Build needs a tool the runner does not ship?** [`build-setup.md`](./build-setup.md).
- **Something not shipping?** [`commands/doctor.md`](./commands/doctor.md) — it audits the setup
  against what the adapters discover on disk.
- **Cutting a release?** [`commands/version.md`](./commands/version.md) (local) then
  [`commands/publish.md`](./commands/publish.md) (CI).
- **Writing a new adapter?** [`adapters/overview.md`](./adapters/overview.md).

## Contents

| Doc | What it covers |
| --- | --- |
| [architecture.md](./architecture.md) | Crate layout, the core/adapter seam, data flow. |
| [commands/version.md](./commands/version.md) | The interactive, local `version` command. |
| [commands/publish.md](./commands/publish.md) | The non-interactive, CI `publish` command. |
| [commands/github-release.md](./commands/github-release.md) | The CI `github-release` command — attaches a build-only package's binaries to a GitHub Release. |
| [commands/check.md](./commands/check.md) | The CI release gate (`release check`). |
| [commands/matrix-build.md](./commands/matrix-build.md) | The `matrix` / `build` CI helpers for cross-compiled binary packages. |
| [commands/init.md](./commands/init.md) | Interactive setup: writes `release.toml`, generates `release.yml`. |
| [commands/config.md](./commands/config.md) | Interactive editor for `release.toml`. |
| [commands/doctor.md](./commands/doctor.md) | Read-only audit of the release setup — errors, warnings, suggestions. |
| [commands/trust.md](./commands/trust.md) | Set up trusted publishing for every package at once. |
| [commands/upgrade.md](./commands/upgrade.md) | Regenerate `release.yml` from `release.toml`. |
| [commands/snapshot.md](./commands/snapshot.md) | Experimental hash-based CI snapshot releases. |
| [commands/self-update.md](./commands/self-update.md) | Update the installed CLI from GitHub Releases. |
| [configuration.md](./configuration.md) | The `release.toml` schema — the committed source of truth. |
| [adapters/overview.md](./adapters/overview.md) | The `Adapter` trait and domain types. |
| [adapters/npm.md](./adapters/npm.md) | The npm adapter — rules, gotchas, commands. |
| [adapters/cargo.md](./adapters/cargo.md) | The cargo adapter — rules and Rust-specific limits. |
| [adapters/generic.md](./adapters/generic.md) | The generic adapter — bring-your-own-commands (e.g. JSR). |
| [changelog-format.md](./changelog-format.md) | Keep a Changelog conventions and rewrite rules. |
| [preflight.md](./preflight.md) | The strict, all-or-nothing compliance gate. |
| [trusted-publishing.md](./trusted-publishing.md) | Publish to npm and crates.io without a stored token. |
| [ci-workflow.md](./ci-workflow.md) | The single `release.yml` model. |
| [build-setup.md](./build-setup.md) | `[[setup]]` — steps run in every job for tooling the runner does not ship. |
| [roadmap.md](./roadmap.md) | Known gaps and upcoming work. |
| [implementation-plan.md](./implementation-plan.md) | Historical phased build plan; useful context, not the current source of truth. |

## Glossary

- **Publishable package** — a library or asset package that gets versioned, tagged, and
  pushed to a registry.
- **Private app** — a non-publishable package; a **graph leaf**. Never versioned or
  published, but its internal dependency ranges are still updated so it stays buildable.
- **Asset package** — a publishable package that also ships prebuilt binary artifacts
  (cross-compiled in CI and attached at publish time). A first-class package, **not** a
  guarded special case.
- **Cascade** — propagating a bump from a package to its internal dependents, transitively.
- **Adapter** — the ecosystem-specific backend behind which registry and manifest knowledge
  lives.

## Conventions used in these docs

- The invoked binary is `release`; the published npm package is `@opentf/release`.
- Code/identifier references point at `crates/<crate>/src/<module>.rs`.
- "Current" = npm + cargo + generic adapters, config-driven via `release.toml`, local
  `version` → release PR → CI `publish`.

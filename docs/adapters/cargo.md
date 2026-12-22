# cargo adapter

The Rust adapter. Implemented in `crates/adapters/src/cargo.rs`, mirroring the
[npm adapter](./npm.md) over `Cargo.toml` and using `toml_edit` for **format-preserving** edits.
It supports both independent (concrete-version) crates and **lockstep workspaces** (see
[versioning](#versioning--lockstep)).

## Workspace discovery

Members come from the root `Cargo.toml`'s `[workspace] members` globs, plus the root crate when the
root manifest declares a `[package]`.

`[workspace] exclude` is honoured the way cargo does it: an excluded path drops everything under it,
unless `members` lists that place literally rather than through a glob.

A repo with **no root `Cargo.toml` at all** declares no crates there, which is an empty result
rather than an error — the mirror of the [npm case](./npm.md#workspace-discovery). A polyglot repo
whose root belongs to another ecosystem (crates under `rust/`, say) would otherwise abort every
command the moment `"crates.io"` was added to `adapters`, taking the working adapters down with it.

## Cascade rule (`dependent_bump`)

Cargo has **no peerDep concept**, so every internal dependent simply needs to pick up the new
version requirement:

```
[dependencies] / [build-dependencies] => Patch
[dev-dependencies]                    => no bump (range updated only)
```

A dev-dependency never reaches the crate's users, so a release of it does not release the
dependent. The core cascade skips dev-dependency edges for every adapter.

## Registry check (`is_published`)

```
cargo info <name>@<version>
```

Success → already published → skip. A "could not find" / "not found" error → not published →
publish it. (Best-effort; the exact check may be refined when the real crates.io release is
wired up.)

## Publish (`publish`)

```
cargo publish -p <name>
```

Run from the workspace root. **crates.io is source-only**, so any `staged_assets` (prebuilt
binaries) are **ignored** — binaries are distributed out-of-band (e.g. GitHub Releases), not via
the registry.

## Path-dependency versions (`resolve_workspace_links`)

`cargo publish` **requires a concrete `version`** on path dependencies. Before publishing, the
adapter injects each internal dependency's current version into its entry:

```toml
# before
core = { path = "../core" }
# after resolve_workspace_links
core = { path = "../core", version = "1.4.2" }
```

## Internal pins in `[workspace.dependencies]`

A workspace can centralize its internal crates in the root table and have members inherit them:

```toml
# root Cargo.toml
[workspace.dependencies]
my-core = { path = "crates/core", version = "0.9.0" }   # ← bumped in lockstep
serde   = "1"                                            # ← external, untouched

# member Cargo.toml
[dependencies]
my-core = { workspace = true }                           # ← inherits; no version injected
```

A lockstep bump rewrites every internal pin here alongside `[workspace.package] version`. Without
that, the pin would strand at the old version and **the workspace stops resolving entirely**:

```
error: failed to select a version for the requirement `my-core = "^0.9.0"`
candidate versions found which didn't match: 0.10.0
```

Selection is structural, never name-based: an entry qualifies only if it has **both** `path` and
`version`. External pins have no `path` and are left alone, and a member's `{ workspace = true }`
entry is never given a conflicting `version` key.

> This lives in the **cargo** adapter. A Cargo workspace configured through the
> [generic](./generic.md) adapter does not get it — see that doc's caveat.

## Range syntax (`format_range`)

A bare version in `Cargo.toml` already means `^version`, so a requirement written from scratch is
the plain version string (`1.2.3`), not `^1.2.3`.

An existing requirement keeps its operator and its precision:

| Old | New version | Written |
| --- | --- | --- |
| `=1.0.0` | `1.1.0` | `=1.1.0` |
| `~1.0` | `1.1.3` | `~1.1` |
| `1.0` | `1.1.0-beta.0` | `1.1.0-beta.0` (only a full version admits a prerelease) |
| `>=1.0, <2.0` | `1.5.0` | unchanged, it admits the version |
| `>=1.0, <2.0` | `2.0.0` | `2.0.0` |

cargo refuses a path dependency whose requirement its version does not satisfy, so a requirement
that cannot be moved in its own style falls back to the plain version. `*` always does: crates.io
rejects it.

## Discovery & edits

- **Discovery** expands `[workspace] members` globs, reads each member's `[package]` name and
  version, and keeps only dependency edges that point at another workspace member (across
  `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`, and their `[target.<cfg>.…]`
  forms).
- **Renamed dependencies** (`core = { package = "acme-core", path = "../core" }`) count as the crate
  they name, in a member or in `[workspace.dependencies]`. A rename with no `path` is an external
  crate, even under a sibling's name: that is how an old release is kept around on purpose.
- **`publish = false`** (or an empty `publish = []`) marks a crate as **not publishable** — the
  cargo analogue of npm's `private: true`.
- **Edits** (`write_version`, `update_dep_range`) go through `toml_edit`, preserving comments,
  key order, and spacing.

## Versioning — lockstep

A workspace that declares a shared `[workspace.package] version` and whose crates inherit it
with `version.workspace = true` is versioned in **lockstep**:

- **Discovery** resolves each inheriting crate's version from `[workspace.package] version`, and
  points its changelog at a **single root `CHANGELOG.md`** (not per-crate).
- **`write_version`** on an inheriting crate bumps the shared `[workspace.package] version` in
  the root manifest, so every inheriting crate moves together. A crate with its own concrete
  `[package] version` is still bumped independently in its own manifest.

This is how the tool releases **its own** binary: `crates/core` and `crates/adapters` are marked
`publish = false` (internal libraries), leaving `opentf-release` as the single publishable
package, and a `version` bump rolls the whole workspace from a root `CHANGELOG.md`.

> If two *publishable* crates both inherit the workspace version but are bumped to different
> versions in one run, the last write wins — lockstep assumes they move together. Give a crate a
> concrete `[package] version` to opt it out.

## Binary distribution (no crates.io)

`cargo publish -p <name>` ships **source** to crates.io and is used only when a cargo package
opts into `mode = "publish"` in [`release.toml`](../configuration.md). For a **binary** tool, the
default `mode = "build-only"` makes [`init`](../commands/init.md) generate a workflow that
cross-compiles a target matrix and attaches the binaries to a **GitHub Release** tagged from
`release.toml`'s `tag_format` — no registry involved. That is how `release` itself is distributed:
download the artifact for your OS. See [ci-workflow.md](../ci-workflow.md).

## See also

- [adapters/overview.md](./overview.md) — the trait these methods implement.
- [adapters/npm.md](./npm.md) — the sibling adapter this mirrors.
- [roadmap.md](../roadmap.md) — what's left for cargo and other ecosystems.

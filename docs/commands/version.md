# `release version`

**Interactive. Run locally. Produces a release PR — never publishes, never writes to `main`.**

```
release version [--dry-run]
```

| Flag | Effect |
| --- | --- |
| `--dry-run` | Compute and print the plan ([summary](#plan-and-final-review)), write nothing. |

Implemented in `crates/core/src/version.rs`.

## What it does, step by step

0. **Fetch tags** — `git fetch --tags origin`. Tags are the release history: they decide which
   packages are first releases and what changed since the last one, so a clone missing the tags
   CI pushed would offer an already-published version again. A failed fetch (offline, auth, a
   local tag that conflicts with the remote) stops the run; a repo with no `origin` warns and
   uses local tags.
1. **Discover** packages via the adapter; build the internal dependency graph.
2. **Strict preflight** ([preflight.md](../preflight.md)) — abort the entire run on *any*
   violation, **before mutating anything**. All violations are printed at once.
3. **Parse `[Unreleased]`** from the configured changelog scope; flag packages with content as
   *pending*.
4. **Prompt** — group pending packages by bump type: first releases, major, minor, then patch. A
   never-released package can ship the version in its manifest as it is, unless that is `0.0.0`: the
   placeholder for "no version chosen yet" has to be bumped, and is never released only because a
   dependency was. Each group includes
   a select-all option for the remaining packages, and each row shows the version the bump
   produces. Anything left unpicked falls through to an open-ended group that asks per package —
   for one already on a prerelease, whether to continue the channel, switch it, or graduate.
   See [stable and prerelease lines](#stable-and-prerelease-lines).
5. **Cascade** — for each bumped package, walk its dependents. Each dependent's bump is
   `adapter.dependent_bump(dep_bump, kind)`. This is **transitive** (every newly bumped
   dependent is re-fed into the walk) and takes the **max** bump when a package is reached by
   multiple paths. The cascade **terminates at private packages** — they are graph leaves and
   are never versioned or published — and **does not follow dev-dependency edges**: a package
   that only dev-depends on a bumped one gets its range updated but is not released. Release
   commits (`chore(release): …`) do not count as changes to a package, so that range edit never
   makes it look changed-but-unnoted on the next run. See [graph](../architecture.md#data-flow).
6. **Compute** new versions and the internal dependency-range updates
   (`adapter.format_range`).
7. **Plan** — render the computed version and range changes. `--dry-run` stops here and writes
   nothing.
8. **Branch** — assert a clean working tree and a checked-out branch (not a detached HEAD).
   - On the default branch: a new `release/<date>` (`release/<date>-2` when an earlier
     release that day still holds the name, locally or on `origin`). Release changes are **never**
     committed onto `main` directly (CI publish triggers on `main`).
   - On any other branch (a feature branch): version **in place**. The release commit lands on
     that branch, so the feature and its version bump merge together.
9. **Apply** on the branch:
   - `adapter.write_version` for every affected **publishable** package.
   - `adapter.update_dep_range` for every changed internal range — **including private apps**
     (so they stay buildable) — but private apps get **no version bump and no publish**.
   - **Changelog rewrite**: move `[Unreleased]` → `## [x.y.z] - YYYY-MM-DD`, leaving a fresh
     empty `[Unreleased]`. Packages that were auto-bumped *only* (no curated notes) get the
     stub `_Dependency updates._`. See [changelog-format.md](../changelog-format.md).
   - `adapter.update_lockfile` — refresh the lockfile in the **same commit**, or a CI install
     will drift.
10. **Final review / confirm** — print the actual `git diff --stat`, then ask
    whether to commit, push, and open the PR. On cancel, generated release-branch changes are
    discarded and the command returns to the original branch.
11. **Commit** (`chore(release): …`), **push**, and **open a PR** via `gh`. On a feature branch
    that already has an open PR, the release commit simply joins it and no second PR is opened.
12. **Offer post-release cleanup** (release branches only) — ask whether to switch back to
    `main`, pull tags, and delete only the local `release/*` branch after the pushed PR branch
    exists. If declined, print the commands to run manually. A feature branch is left checked out
    and never deleted.

Merging that PR is what triggers CI [`publish`](./publish.md).

## Plan And Final Review

The plan is shown by `--dry-run` and is included in the final review:

```
Version Bumps (Direct & Indirect):
  Package       | Old   | New   | Reason
  @opentf/core  | 1.2.0 | 2.0.0 | major, selected

Internal Range Updates:
  Consumer    | Dependency   | Old    | New    | Notes
  playground | @opentf/core | ^1.2.0 | ^2.0.0 | private app (not published)

Changed Files:
  Cargo.toml      | 2 +-
  CHANGELOG.md    | 8 +++++++-

```

Three blocks: explicitly **selected** packages, **auto-bumped** dependents (with the reason),
and **internal range updates** (private apps flagged "range updated, NOT published").

## Stable and prerelease lines

A package's stable and prerelease lines advance independently, but only one of them fits in the
manifest. So while a package is mid-prerelease, the manifest holds the prerelease head and the
**stable head is read from the last stable tag** — prerelease tags are skipped when resolving it.

For a package whose manifest is `1.0.0-beta.3` with a last stable tag of `0.13.0`:

| Group picked in            | Base       | Result          |
| -------------------------- | ---------- | --------------- |
| Minor                      | `0.13.0`   | `0.14.0`        |
| Patch                      | `0.13.0`   | `0.13.1`        |
| Other → continue `beta`    | manifest   | `1.0.0-beta.4`  |
| Other → graduate to stable | manifest   | `1.0.0`         |

The Minor row renders as `@scope/pkg  0.13.0 -> 0.14.0  [1.0.0-beta.3 in flight]` so the line being
advanced is unambiguous. Two cases keep reading the manifest instead of a tag: a package with no
stable tag yet (nothing to cut from), and any package whose manifest is already stable — its
manifest may legitimately run ahead of its last tag, and a tag must never pull a version backwards.

## Invariants

- No release commit is created and nothing is pushed before the final diff confirmation.
- If the user cancels at the final confirmation, generated release changes are discarded.
- If a step fails before the release commit exists (a manifest write, the lockfile refresh, a
  `post_version` hook, a git commit hook), the edits are undone and the original branch is checked
  out again, with the release branch it created removed. What a hook
  did outside the git tree, or to ignored files, is not undone, and neither is a run killed by
  Ctrl+C.
- If the push fails, the reviewed release commit is kept and the error says how to push it.
- Private apps: ranges updated, **never** bumped or published.
- Packages listed in `skip_publish` are treated like private apps by the release tool even if their
  manifest is publishable.
- The working tree must be clean. Started on `main`, all release writes land on `release/*`;
  started on another branch, they land on that branch. Nothing is ever committed to `main`.
- Preflight runs to completion (and can abort) before the first prompt.

## See also

- [preflight.md](../preflight.md) — the gate that runs in step 2.
- [changelog-format.md](../changelog-format.md) — the rewrite rules in step 9.
- [publish.md](./publish.md) — what the merged PR triggers.

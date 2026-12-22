# `release trust`

**Set up [trusted publishing](../trusted-publishing.md) for every package in one run.**

```
release trust              # set up everything that can be set up now
release trust --dry-run    # show the plan, change nothing
release trust --all        # include npm packages with no version waiting to be published
release trust --yes        # no confirmation
```

Local and interactive: it needs your npm login and 2FA. Implemented in `crates/cli/src/trust.rs`.

## What it does

1. Finds the npm packages and crates this repo publishes, and looks each one up on its registry.
2. Shows the plan and asks once:

   | Group | Meaning |
   | --- | --- |
   | set up now | Crates that exist, and npm packages whose current version is not published yet. |
   | later | npm packages with nothing to publish. npm deletes a setup not used within 2 days, so they wait for their next release. `--all` includes them. |
   | first release | Not on the registry yet. The first version needs the token secret. |

3. Sets `publish.trusted = true` and regenerates `release.yml` if it lacks `id-token: write`. A
   workflow you edited by hand is shown and asked about, and with `--yes` left alone.
4. **npm** — runs `npm trust github … --allow-publish` for each package. Tick "skip for the next 5
   minutes" in the browser to approve them all at once.
5. **crates.io** — asks for an API token with only the `trusted-publishing` scope, or reads
   `CRATES_IO_TRUST_TOKEN`. It is not stored.

What is already set up is skipped. A package that fails does not stop the others; the failures are
listed at the end and the exit code is non-zero.

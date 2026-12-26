# release.opentechf.org — the OTF Release website

The marketing site and documentation for [`release`](../README.md), built with
the [AFW framework](https://afw.opentechf.org) (`@opentf/afw` + `@opentf/afw-docs`,
via esdev) and prerendered to static HTML. Deployed to Cloudflare Workers static
assets as `release.opentechf.org`.

## Develop

From the repo root, with [tsr](https://tsr.opentechf.org) as the task runner:

```sh
tsr site-install   # pnpm install (frozen lockfile)
tsr site           # start the dev server on :5173
tsr site-build     # static-build to website/dist
tsr site-preview   # preview the production build
tsr --list         # every task
```

Equivalently, inside `website/`: `pnpm install`, `pnpm dev`, `pnpm build`,
`pnpm preview`.

## Content

Everything is hand-written in place — there is no generation step:

- Landing page: `app/page.jsx` (+ `components/InstallTabs.jsx`).
- Docs: `app/docs/**/page.mdx` with the sidebar defined in `app/docs/layout.jsx`.
  Written from scratch against the tool's behavior; the repo's `docs/` tree is
  the engineering reference and is not copied verbatim.
- `public/install.sh` / `public/install.ps1` are copies of the repo-root
  installers, served statically so `https://release.opentechf.org/install.sh`
  is the canonical one-liner. Refresh them by copying when the root scripts
  change. `src/version.js` is the navbar version badge — bump it with the
  workspace version in `../Cargo.toml`.

## Deploy

Deployment is manual (Cloudflare Workers static assets; config in
`wrangler.jsonc`):

```sh
tsr site-build          # from the repo root
cd website && wrangler deploy
```

For Cloudflare Workers Builds (fresh host), use `scripts/build-site.sh` at the
repo root — it unshallows the clone (for "last updated" dates), installs the
pinned pnpm if missing, then does the frozen install and build. Settings:
root directory `website`, build command `bash ../scripts/build-site.sh`,
deploy command `npx wrangler deploy`, `SKIP_DEPENDENCY_INSTALL=1`.

`wrangler.jsonc` serves `./dist` with `drop-trailing-slash` (routes are
prerendered to `<path>/index.html` and named without a trailing slash) and
`404-page` (unknown URLs answer `dist/404.html`).

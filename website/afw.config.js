import { defineDocsConfig } from "@opentf/afw-docs/config";

import { version } from "./src/version.js";

const GITHUB = "https://github.com/Open-Tech-Foundation/release";

export default defineDocsConfig({
  // Canonical site origin — required for production builds (absolute feed/OG URLs).
  site: { url: "https://release.opentechf.org" },

  docs: {
    title: "OTF Release",
    description:
      "Manual-bump, changelog-aware release CLI — single projects and monorepos, including polyglot setups.",
    // Keep in step with [workspace.package] version in ../Cargo.toml (src/version.js).
    version: `v${version}`,
    homeUrl: "/",
    github: GITHUB,
    // Enables the per-page "Edit this page" link (with `lastUpdated`).
    repoUrl: GITHUB,
    // No GitHub text link: the navbar already renders the GitHub icon (from
    // `github` above) next to the search and theme controls.
    nav: [
      { label: "Home", href: "/" },
      { label: "Docs", href: "/docs" },
    ],
    // Footer chrome is rendered by components/SiteFooter.jsx.
    footer: {},
    // Navbar search (static index built after prerendering, into dist/_search/).
    search: { provider: "afw" },
    // Per-page "Last updated" line, from the file's last git commit.
    lastUpdated: true,
  },
});

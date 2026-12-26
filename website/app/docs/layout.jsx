import { DocsLayout } from "@opentf/afw-docs";

import config from "../../afw.config.js";

// The docs sidebar is an explicit tree, mirroring docs/README.md in the repo:
// start-here path first, then core concepts, every command, the adapters, and
// the meta pages. Group nodes have `items` and no `path`; leaves have `path`.
const NAV = [
  {
    title: "Getting started",
    items: [
      { title: "Overview", path: "/docs" },
      { title: "Installation", path: "/docs/installation" },
      { title: "Architecture", path: "/docs/architecture" },
    ],
  },
  {
    title: "Core concepts",
    items: [
      { title: "release.toml configuration", path: "/docs/configuration" },
      { title: "CI workflow", path: "/docs/ci-workflow" },
      { title: "Changelog format", path: "/docs/changelog-format" },
      { title: "Preflight gate", path: "/docs/preflight" },
      { title: "Trusted publishing", path: "/docs/trusted-publishing" },
      { title: "Build setup", path: "/docs/build-setup" },
    ],
  },
  {
    title: "Commands",
    items: [
      { title: "init — set up a repo", path: "/docs/commands/init" },
      { title: "version — cut a release locally", path: "/docs/commands/version" },
      { title: "publish — publish from CI", path: "/docs/commands/publish" },
      { title: "check — the CI release gate", path: "/docs/commands/check" },
      { title: "matrix / build — binary builds", path: "/docs/commands/matrix-build" },
      { title: "github-release — release assets", path: "/docs/commands/github-release" },
      { title: "config — edit release.toml", path: "/docs/commands/config" },
      { title: "doctor — audit the setup", path: "/docs/commands/doctor" },
      { title: "trust — trusted publishing setup", path: "/docs/commands/trust" },
      { title: "upgrade — regenerate release.yml", path: "/docs/commands/upgrade" },
      { title: "snapshot — CI snapshots", path: "/docs/commands/snapshot" },
      { title: "self-update — update the CLI", path: "/docs/commands/self-update" },
    ],
  },
  {
    title: "Adapters",
    items: [
      { title: "Overview", path: "/docs/adapters/overview" },
      { title: "npm", path: "/docs/adapters/npm" },
      { title: "Cargo", path: "/docs/adapters/cargo" },
      { title: "Generic", path: "/docs/adapters/generic" },
    ],
  },
  {
    title: "Reference",
    items: [
      { title: "Roadmap & known gaps", path: "/docs/roadmap" },
      { title: "TUI configuration coverage", path: "/docs/tui-config-coverage" },
    ],
  },
];

export default function DocsSectionLayout(props) {
  return (
    <DocsLayout config={config.docs} nav={NAV} frame={false}>
      {props.children}
    </DocsLayout>
  );
}

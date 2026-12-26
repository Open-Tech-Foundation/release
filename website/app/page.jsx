import { Badge, Button, Card, Stepper } from "@opentf/afw-ui";

import EcosystemIcon from "../components/EcosystemIcon.jsx";
import FlowSnippet from "../components/FlowSnippet.jsx";

export const metadata = {
  title: "Manual-bump, changelog-aware release CLI",
  description:
    "A single Rust binary that moves a repo from curated release notes to a release PR, then to CI-driven publishing — for single projects and polyglot monorepos alike.",
  openGraph: {
    siteName: "OTF Release",
    type: "website",
    image: "/assets/og.png",
  },
};

const FLOW = [
  { n: "1", title: "Init", text: "release init writes release.toml and the release workflow." },
  { n: "2", title: "Prepare notes", text: "Curated CHANGELOG.md [Unreleased], or generated from commits." },
  { n: "3", title: "Version", text: "Choose bumps; cascades, manifests, and changelog update themselves." },
  { n: "4", title: "Release PR", text: "Review the plan before anything is committed or opened." },
  { n: "5", title: "Publish", text: "Merge — CI publishes registries and/or binary artifacts in order." },
];

const FEATURES = [
  {
    title: "Humans choose the bump",
    text: "Manual-bump by design: you pick what to release and how much. The tool never guesses a version for you.",
  },
  {
    title: "Dependency cascades",
    text: "Bump a package and its internal dependents follow adapter-owned rules — npm peer deps mirror, downstream packages patch, transitively.",
  },
  {
    title: "Polyglot, one transaction",
    text: "npm, Cargo, JSR, and generic manifests version together in a single release run. Private packages and apps are never versioned, but their internal ranges still update.",
  },
  {
    title: "Curated or generated notes",
    text: "Release from your hand-written [Unreleased] notes, or let release generate them from commits since the last tag.",
  },
  {
    title: "Matrix binaries, everywhere",
    text: "Cross-compiled artifacts for Linux (glibc + musl), macOS, Windows, and FreeBSD — shipped as archives with checksums and GitHub build provenance.",
  },
  {
    title: "A workflow you generate, then own",
    text: "release.yml is generated from your release.toml — check, build, publish — as an editable scaffold, not a black box.",
  },
];

const ADAPTERS = [
  { name: "npm", href: "/docs/adapters/npm", text: "Workspaces, preserved range operators, workspace:* resolution, npm view checks." },
  { name: "Cargo", href: "/docs/adapters/cargo", text: "Workspaces, concrete and workspace-inherited versions, path-dependency updates." },
  { name: "JSR", href: "/docs/adapters/generic", text: "Native JSR/Deno support via the generic adapter: deno.json / jsr.json, imports ranges." },
  { name: "Generic", href: "/docs/adapters/generic", text: "Bring your own manifest fields and publish command for any other registry." },
  { name: "PyPI", text: "Python packages — planned adapter.", notYet: true },
  { name: "Maven", text: "Java artifacts via Maven — planned adapter.", notYet: true },
  { name: "Go", text: "Go modules — planned adapter.", notYet: true },
  { name: "Packagist", text: "PHP packages via Composer — planned adapter.", notYet: true },
  { name: "NuGet", text: ".NET packages — planned adapter.", notYet: true },
  { name: "RubyGems", text: "Ruby gems — planned adapter.", notYet: true },
  { name: "Pub.dev", text: "Dart & Flutter packages — planned adapter.", notYet: true },
  { name: "Hex", text: "Elixir & Gleam packages — planned adapter.", notYet: true },
];

const LOCAL_COMMANDS = [
  { name: "init", href: "/docs/commands/init", text: "Interactive setup: release.toml + release.yml." },
  { name: "version", href: "/docs/commands/version", text: "The local release flow: bumps, cascades, release PR." },
  { name: "config", href: "/docs/commands/config", text: "Interactive editor for release.toml." },
  { name: "doctor", href: "/docs/commands/doctor", text: "Read-only audit of your release setup (also a CI gate)." },
  { name: "trust", href: "/docs/commands/trust", text: "Set up trusted publishing: npm 2FA + crates.io." },
  { name: "upgrade", href: "/docs/commands/upgrade", text: "Regenerate release.yml from release.toml." },
  { name: "self-update", href: "/docs/commands/self-update", text: "Update the installed CLI from GitHub Releases." },
];

const CI_COMMANDS = [
  { name: "check", href: "/docs/commands/check", text: "The CI gate: does this commit release anything?" },
  { name: "matrix / build", href: "/docs/commands/matrix-build", text: "Cross-compiled per-target binary builds." },
  { name: "publish", href: "/docs/commands/publish", text: "CI publishing in dependency order, idempotent and resumable." },
  { name: "github-release", href: "/docs/commands/github-release", text: "Attach staged binaries to a GitHub Release." },
  { name: "snapshot", href: "/docs/commands/snapshot", text: "Hash-based CI snapshot releases (experimental)." },
];

function Section({ eyebrow, title, children }) {
  return (
    <section className="mx-auto w-full max-w-6xl px-6 py-14">
      <p className="text-center font-mono text-xs font-semibold uppercase tracking-widest text-brand-600 dark:text-brand-400">
        {eyebrow}
      </p>
      <h2 className="mt-2 text-center text-3xl font-bold tracking-tight text-zinc-900 dark:text-zinc-50">
        {title}
      </h2>
      {children}
    </section>
  );
}

function CommandCards({ commands }) {
  return (
    <div className="mt-6 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
      {commands.map((c) => (
        <a
          key={c.name}
          href={c.href}
          className="rounded-xl border border-zinc-200 bg-white p-5 transition-colors hover:border-brand-500 dark:border-zinc-800 dark:bg-zinc-900"
        >
          <code className="font-mono text-sm font-semibold text-brand-600 dark:text-brand-400">
            release {c.name}
          </code>
          <p className="mt-2 text-sm leading-relaxed text-zinc-600 dark:text-zinc-400">{c.text}</p>
        </a>
      ))}
    </div>
  );
}

export default function Home() {
  return (
    <main>
      {/* Hero: text left, demo image right (stacked on small screens). */}
      <div className="hero-dot-grid border-b border-zinc-200 dark:border-zinc-800">
        <div className="mx-auto grid max-w-6xl items-center gap-12 px-6 pb-16 pt-20 lg:grid-cols-2">
          <div className="text-left">
          <Badge tone="accent" variant="soft">
            Alpha
          </Badge>
          <h1 className="mt-6 text-5xl font-bold tracking-tight text-zinc-900 dark:text-zinc-50">
            Release, on your terms.
          </h1>
          <p className="mt-5 max-w-xl text-lg leading-relaxed text-zinc-600 dark:text-zinc-400">
            <code className="font-semibold text-brand-600 dark:text-brand-400">release</code>{" "}
            is a manual-bump, changelog-aware release CLI for single projects and polyglot
            monorepos. Humans choose what to release and how much to bump — the tool handles
            dependency cascades, manifest edits, changelog updates, tags, publishing order,
            and the generated release workflow.
          </p>
          <div className="mt-8 flex flex-wrap items-center gap-3">
            <Button href="/docs/installation" variant="filled" size="lg">
              <svg
                viewBox="0 0 24 24"
                width="18"
                height="18"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <path d="M5 12h14" />
                <path d="m12 5 7 7-7 7" />
              </svg>
              Get started
            </Button>
          </div>
          </div>
          <div>
            <a
              href="/docs/commands/version"
              className="block overflow-hidden rounded-2xl border border-zinc-300 bg-white shadow-xl dark:border-zinc-700 dark:bg-zinc-900"
            >
              <span className="flex items-center gap-2 border-b border-zinc-200 bg-zinc-50 px-4 py-2.5 dark:border-zinc-800 dark:bg-zinc-900">
                <span className="h-3 w-3 rounded-full bg-[#ff5f57]" aria-hidden="true" />
                <span className="h-3 w-3 rounded-full bg-[#febc2e]" aria-hidden="true" />
                <span className="h-3 w-3 rounded-full bg-[#28c840]" aria-hidden="true" />
                <span className="flex-1 text-center font-mono text-xs text-zinc-500 dark:text-zinc-400">
                  release version
                </span>
                <span className="w-10" aria-hidden="true" />
              </span>
              <img
                src="/assets/version-preview.png"
                alt="release version — the interactive Release Review: chosen bumps, dependency-rule cascades, dependency-range updates, and changed files, confirmed before the release PR is opened"
                className="block w-full"
              />
            </a>
            <p className="mt-3 text-center text-sm text-zinc-500 dark:text-zinc-500">
              The Release Review: every bump, cascade, and file change — confirmed before the
              release PR is opened.
            </p>
          </div>
        </div>
      </div>

      {/* Flow */}
      <Section eyebrow="The flow" title="From notes to published, in five steps">
        <div className="mx-auto mt-10 max-w-4xl text-left">
          <Stepper
            label="Release flow"
            step={FLOW.length + 1}
            steps={FLOW.map((step) => ({ label: step.title, description: step.text }))}
          />
        </div>
        <FlowSnippet />
      </Section>

      {/* Features */}
      <div className="border-y border-zinc-200 bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-900/40">
        <Section eyebrow="Why release" title="Built for repos that ship more than one thing">
          <div className="mt-10 grid gap-4 md:grid-cols-2 lg:grid-cols-3">
            {FEATURES.map((f) => (
              <Card key={f.title} variant="outline" className="p-6">
                <h3 className="font-semibold text-zinc-900 dark:text-zinc-50">{f.title}</h3>
                <p className="mt-2 text-sm leading-relaxed text-zinc-600 dark:text-zinc-400">
                  {f.text}
                </p>
              </Card>
            ))}
          </div>
        </Section>
      </div>

      {/* Adapters */}
      <Section eyebrow="Adapters" title="Ecosystems behind one interface">
        <p className="mx-auto mt-4 max-w-2xl text-center text-zinc-600 dark:text-zinc-400">
          Adapters own everything ecosystem-specific — manifest reads, range syntax, cascade
          rules, registry checks, publish commands. The core never reads a{" "}
          <code>package.json</code> or <code>Cargo.toml</code> directly.
        </p>
        <div className="mt-10 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          {ADAPTERS.map((a) =>
            a.notYet ? (
              <div
                key={a.name}
                className="rounded-xl border border-dashed border-zinc-300 bg-zinc-50/60 p-6 dark:border-zinc-700 dark:bg-zinc-900/40"
              >
                <div className="flex items-start justify-between gap-3">
                  <EcosystemIcon name={a.name} />
                  <Badge tone="warning" variant="soft" size="sm">
                    Not yet
                  </Badge>
                </div>
                <h3 className="mt-3 font-semibold text-zinc-700 dark:text-zinc-300">{a.name}</h3>
                <p className="mt-2 text-sm leading-relaxed text-zinc-500 dark:text-zinc-400">
                  {a.text}
                </p>
              </div>
            ) : (
              <a
                key={a.name}
                href={a.href}
                className="rounded-xl border border-zinc-200 bg-white p-6 transition-colors hover:border-brand-500 dark:border-zinc-800 dark:bg-zinc-900"
              >
                <EcosystemIcon name={a.name} />
                <h3 className="mt-3 font-semibold text-zinc-900 dark:text-zinc-50">{a.name}</h3>
                <p className="mt-2 text-sm leading-relaxed text-zinc-600 dark:text-zinc-400">
                  {a.text}
                </p>
              </a>
            ),
          )}
        </div>
      </Section>

      {/* Commands */}
      <div className="border-t border-zinc-200 dark:border-zinc-800">
        <Section eyebrow="Commands" title="Grouped by where they run">
          <h3 className="mt-10 text-left text-xl font-semibold text-zinc-900 dark:text-zinc-50">
            On your machine
          </h3>
          <p className="mt-1 text-left text-sm text-zinc-500 dark:text-zinc-500">
            Interactive commands you run while developing a release.
          </p>
          <CommandCards commands={LOCAL_COMMANDS} />

          <h3 className="mt-12 text-left text-xl font-semibold text-zinc-900 dark:text-zinc-50">
            In CI
          </h3>
          <p className="mt-1 text-left text-sm text-zinc-500 dark:text-zinc-500">
            Non-interactive commands the generated workflow runs on merge.
          </p>
          <CommandCards commands={CI_COMMANDS} />
          <p className="mt-8 text-center text-sm text-zinc-500 dark:text-zinc-500">
            Known gaps, honestly: <code>snapshot</code> is experimental, GitHub is the only
            implemented forge, and <code>upgrade</code> is partial.{" "}
            <a href="/docs/roadmap" className="font-semibold text-brand-600 hover:text-brand-500 dark:text-brand-400">
              See the roadmap
            </a>
            .
          </p>
        </Section>
      </div>

      {/* CTA */}
      <div className="border-t border-zinc-200 bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-900/40">
        <div className="mx-auto max-w-4xl px-6 py-16 text-center">
          <h2 className="text-3xl font-bold tracking-tight text-zinc-900 dark:text-zinc-50">
            Cut your next release with release
          </h2>
          <p className="mx-auto mt-3 max-w-xl text-zinc-600 dark:text-zinc-400">
            One binary, one config file, one generated workflow — from curated notes to a
            published release.
          </p>
          <div className="mt-6 flex flex-wrap items-center justify-center gap-3">
            <Button href="/docs" variant="filled" size="lg">
              Read the docs
            </Button>
          </div>
        </div>
      </div>
    </main>
  );
}

import { Navbar } from "@opentf/afw-docs";

import SiteFooter from "../components/SiteFooter.jsx";
import config from "../afw.config.js";

// Site-wide SEO defaults, merged under every route's own `metadata`: the
// template brands each page title, and the description stands in for a page
// that has none. Canonical and og:url come from each page's path.
export const metadata = {
  titleTemplate: "%s — OTF Release",
  description:
    "Manual-bump, changelog-aware release CLI — single projects and monorepos, including polyglot setups. Humans choose what to release and how much to bump; the tool handles cascades, manifests, changelogs, tags, and publishing.",
  openGraph: {
    siteName: "OTF Release",
    type: "website",
    image: "/assets/og.png",
  },
  // Share-card extras renderHead doesn't model natively (og:image dimensions).
  meta: [
    { property: "og:locale", content: "en_US" },
    { property: "og:image:width", content: "1200" },
    { property: "og:image:height", content: "630" },
    {
      property: "og:image:alt",
      content: "OTF Release — manual-bump, changelog-aware release CLI",
    },
  ],
  jsonLd: {
    "@context": "https://schema.org",
    "@graph": [
      {
        "@type": "WebSite",
        name: "OTF Release",
        url: "https://release.opentechf.org",
        description:
          "Manual-bump, changelog-aware release CLI — single projects and monorepos, including polyglot setups.",
      },
      {
        "@type": "SoftwareApplication",
        name: "OTF Release",
        url: "https://release.opentechf.org",
        applicationCategory: "DeveloperApplication",
        operatingSystem: "Linux, macOS, Windows, FreeBSD",
        license: "https://opensource.org/licenses/MIT",
        offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
        sameAs: ["https://github.com/Open-Tech-Foundation/release"],
      },
    ],
  },
};

// Site-wide shell: the afw-docs Navbar + Footer wrap every route (landing,
// docs). Docs sections render `DocsLayout` with `frame={false}` so they slot
// their sidebar · content · TOC grid inside this shared chrome.
export default function RootLayout(props) {
  return (
    <div class="afwd-shell">
      <Navbar config={config.docs} />
      <div class="afwd-shell-body">{props.children}</div>
      <SiteFooter />
    </div>
  );
}

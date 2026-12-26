// The Flow section's shell snippet, highlighted with @opentf/syntax-highlighter.
//
// Nothing here may hold up hydration:
// - Prerender (no `document`): `html` is highlighted, so first paint already
//   has colors, with or without JavaScript.
// - Browser (client-side navigation home): `html` is the plain escaped code
//   and nothing is awaited; FlowSnippet colors it after mount by loading the
//   highlighter in the background.
export const FLOW_CODE = `release init              # writes release.toml + release.yml
release version           # choose bumps, review, open the PR
release version --dry-run # preview the plan; change nothing
# merge the release PR — CI runs check → build → publish`;

const escapeHtml = (text) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** The snippet as escaped `<span class="sh-*">` HTML. */
export async function highlightFlow() {
  const { highlightCode } = await import("@opentf/syntax-highlighter");
  return (await highlightCode(FLOW_CODE, { language: "sh" })).html;
}

/** Highlighted when prerendering, plain escaped when rendered in the browser. */
export const flowHtml =
  typeof document === "undefined" ? await highlightFlow() : escapeHtml(FLOW_CODE);

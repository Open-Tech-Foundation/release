// The Flow section's terminal snippet: an afw-ui CodeBlock whose contents are
// highlighted with @opentf/syntax-highlighter (see flow-highlight.js).
import { RawHtml, onMount } from "@opentf/afw";
import { CodeBlock } from "@opentf/afw-ui";

import { flowHtml, highlightFlow } from "./flow-highlight.js";

export default function FlowSnippet() {
  let html = $state(flowHtml);
  const root = $ref();

  onMount(() => {
    // Hydrated from the prerender: already colored, nothing to load.
    if (root.querySelector("[class^='sh-']")) return;
    highlightFlow().then(
      (highlighted) => {
        html = highlighted;
      },
      () => {},
    );
  });

  return (
    <div ref={root} className="mx-auto mt-10 max-w-2xl text-left">
      <CodeBlock label="Terminal" language="sh">
        <RawHtml html={html} />
      </CodeBlock>
    </div>
  );
}

// Install tabs for the landing page: afw-ui Tabs over CodeBlock panels.
// The canonical one-liners are served from this site's own public/
// (install.sh / install.ps1, copies of the repo-root installers), plus the
// from-source fallback.
import { CodeBlock, Tab, TabList, TabPanel, Tabs } from "@opentf/afw-ui";

const TABS = [
  {
    id: "unix",
    title: "Linux / macOS / FreeBSD",
    code: "curl -fsSL https://release.opentechf.org/install.sh | bash",
  },
  {
    id: "windows",
    title: "Windows (PowerShell)",
    code: "irm https://release.opentechf.org/install.ps1 | iex",
  },
  {
    id: "source",
    title: "From source",
    code: "cargo install --git https://github.com/Open-Tech-Foundation/release",
  },
];

export default function InstallTabs() {
  let activeId = $state("unix");

  return (
    <div className="overflow-hidden rounded-xl border border-zinc-200 text-left shadow-xl dark:border-zinc-800">
      <Tabs
        variant="line"
        value={activeId}
        onValueChange={(v) => {
          activeId = v;
        }}
      >
        <TabList aria-label="Install method">
          {TABS.map((tab) => (
            <Tab value={tab.id}>{tab.title}</Tab>
          ))}
        </TabList>
        {TABS.map((tab) => (
          <TabPanel value={tab.id}>
            <CodeBlock language="sh">{tab.code}</CodeBlock>
          </TabPanel>
        ))}
      </Tabs>
    </div>
  );
}

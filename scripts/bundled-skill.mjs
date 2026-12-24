import { readFileSync } from "node:fs";

/** The skill's references, in reading order, by the heading each starts with. */
const REFERENCES = {
  "writing-notes.md": "writing-notes",
  "study-notes.md": "study-notes",
  "visual-authoring.md": "diagrams-charts-and-step-cards",
  "themes.md": "themes",
  "agent-connection.md": "agent-connection",
};

/** The agent skill as one Markdown file, its references inlined. */
export function bundledSkill() {
  const skillDir = new URL("../skills/reze/", import.meta.url);
  const read = (name) => readFileSync(new URL(name, skillDir), "utf8").trim();
  let text = [read("SKILL.md"), ...Object.keys(REFERENCES).map((name) => read(`references/${name}`))].join("\n\n") + "\n";
  for (const [name, heading] of Object.entries(REFERENCES)) {
    text = text.replaceAll(`(references/${name})`, `(#${heading})`).replaceAll(`(${name})`, `(#${heading})`);
  }
  return text;
}

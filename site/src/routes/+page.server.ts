import en from "../../../README.md?raw";
import ko from "../../../README.ko.md?raw";
import { getLocale } from "#lib/paraglide/runtime.js";
import { markdown, translation } from "#lib/server/markdown.js";
import { modules, version } from "#lib/server/modules.js";

const readme = translation("README.md", en, ko);
const headings = (source: string) => source.split(/^## /m);
const names = headings(en).map((section) => section.split("\n")[0]);

export const load = () => {
  const sections = headings(readme[getLocale()]);
  function section(name: string) {
    const source = sections[names.indexOf(name)];
    if (!source) throw new Error(`README.md: missing ${name}`);
    const [title, ...body] = source.split("\n");
    return { title, body: body.join("\n").trim() };
  }
  const intro = section("# jeopseon").body.split(/\n\n/)[1];
  const limits = section("What it is not");
  const design = section("How it is built");
  const use = section("Use");
  // The contract starts with the paragraph introducing the bullet list after the two steps.
  const blocks = markdown
    .parse(design.body, {})
    .filter((token) => token.level === 0 && token.nesting === 1);
  const list = blocks.findIndex((token) => token.type === "bullet_list_open");
  const contract = blocks[list - 1];
  if (!intro || contract?.type !== "paragraph_open" || !contract.map)
    throw new Error("README.md: missing introduction or contract");
  const lines = design.body.split("\n");
  const example = /```toml\n([\s\S]+?)\n```/.exec(use.body)?.[1];
  if (!example?.includes('tag = "v' + version + '"') || !readme.en.includes(example))
    throw new Error(
      "README: expected the same Cargo example with the package version in both languages",
    );
  return {
    version,
    modules: modules(),
    intro: markdown.render(intro),
    limits: { title: limits.title, html: markdown.render(limits.body) },
    design: {
      title: design.title,
      html: markdown.render(lines.slice(0, contract.map[0]).join("\n")),
    },
    contract: markdown.render(lines.slice(contract.map[0]).join("\n")),
    use: markdown.render(use.body),
  };
};

import changes from "../../../../CHANGELOG.md?raw";
import { getLocale } from "#lib/paraglide/runtime.js";
import { markdown, translation } from "./markdown.js";

const files = import.meta.glob<string>("../../../../docs/{*,ko/*}.md", {
  query: "?raw",
  import: "default",
  eager: true,
});
for (const path of Object.keys(files)) {
  if (path.includes("/docs/ko/") && !files[path.replace("/docs/ko/", "/docs/")])
    throw new Error(`${path}: missing English original`);
}

function document(source: string) {
  const tokens = markdown.parse(source, {});
  if (tokens[0]?.tag !== "h1") throw new Error("A document must begin with a title");
  const title = tokens[1].content;
  const sections: { id: string; text: string; nested: boolean }[] = [];
  for (const [i, token] of tokens.entries()) {
    if (token.type !== "heading_open" || token.tag === "h1") continue;
    const id = `section-${sections.length + 1}`;
    token.attrSet("id", id);
    const text =
      tokens[i + 1].children?.map((child) => child.content).join("") || tokens[i + 1].content;
    sections.push({ id, text, nested: token.tag !== "h2" });
  }
  return { title, sections, html: markdown.renderer.render(tokens, markdown.options, {}) };
}

const articles = new Map(
  Object.entries(files).flatMap(([path, en]) => {
    const slug = /\/docs\/([^/]+)\.md$/.exec(path)?.[1];
    if (!slug) return [];
    if (slug === "changelog") throw new Error("docs/changelog.md would hide CHANGELOG.md");
    const pair = translation(path, en, files[path.replace("/docs/", "/docs/ko/")]);
    return [[slug, { en: document(pair.en), ko: document(pair.ko) }] as const];
  }),
);
const changelog = document(changes);

export function list() {
  const locale = getLocale();
  return Array.from(articles, ([slug, pair]) => ({ slug, title: pair[locale].title }));
}

export function article(slug: string) {
  return slug === "changelog" ? changelog : articles.get(slug)?.[getLocale()];
}

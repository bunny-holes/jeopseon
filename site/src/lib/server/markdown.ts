import MarkdownIt from "markdown-it";

// Only repository Markdown reaches {@html}. Keep raw HTML disabled.
export const markdown = new MarkdownIt({ html: false });

/** Match headings by name as well as depth, even when adjacent sections have the same depth. */
export function translation(file: string, en: string, ko: string) {
  if (!ko) throw new Error(`${file}: missing Korean translation`);
  const headings = (source: string) => {
    const tokens = markdown.parse(source, {});
    return tokens.flatMap((token, i) =>
      token.type === "heading_open" ? [{ tag: token.tag, title: tokens[i + 1].content }] : [],
    );
  };
  const original = headings(en);
  const translated = headings(ko);
  if (!original.length || original.length !== translated.length)
    throw new Error(`${file}: heading counts differ`);
  for (const [i, { tag, title }] of original.entries()) {
    const heading = translated[i];
    const marker = ` <!-- ${title} -->`;
    if (
      heading.tag !== tag ||
      !heading.title.endsWith(marker) ||
      !heading.title.slice(0, -marker.length).trim()
    )
      throw new Error(`${file}: expected ${tag} translation of "${title}" at heading ${i + 1}`);
  }
  return { en, ko: ko.replace(/^(#+ .+) <!-- .+ -->$/gm, "$1") };
}

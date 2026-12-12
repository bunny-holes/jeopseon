import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { parseHTML } from "linkedom";

const read = (file) => readFileSync(file, "utf8");
const en = JSON.parse(read("messages/en.json"));
const ko = JSON.parse(read("messages/ko.json"));
assert.deepEqual(Object.keys(en).sort(), Object.keys(ko).sort(), "Message keys must match");
for (const key of Object.keys(en)) {
  assert(en[key].trim() && ko[key].trim(), `Empty message: ${key}`);
  const variables = (text) => (text.match(/\{\w+\}/g) ?? []).sort();
  assert.deepEqual(variables(en[key]), variables(ko[key]), `Message parameters: ${key}`);
}

const colours =
  /#[\da-f]{3,4}\b|#[\da-f]{6}(?:[\da-f]{2})?\b|\b(?:rgba?|hsla?|hwb|(?:ok)?l(?:ab|ch)|color)\(|\b(?:bg|text|border|fill|stroke)-(?:black|white|[a-z]+-\d{2,3})\b|(?:color|fill|stroke|background)\s*[:=]\s*["']?(?:red|blue|green|black|white|orange)\b/i;
for (const file of readdirSync("src", { recursive: true })) {
  if (/\.(svelte|css)$/.test(file)) assert.doesNotMatch(read("src/" + file), colours, file);
}
console.log(`Checked ${Object.keys(en).length} message pairs and component colours.`);

if (process.argv.includes("--built")) {
  const docs = readdirSync("../docs").filter((name) => name.endsWith(".md"));
  const paths = [
    "/",
    "/docs/",
    "/docs/changelog/",
    ...docs.map((name) => "/docs/" + name.slice(0, -3) + "/"),
  ];
  const pages = readdirSync("build", { recursive: true }).filter((name) => name.endsWith(".html"));
  assert.equal(pages.length, paths.length * 2, "Expected both languages for every page");
  for (const path of paths) {
    const urls = { en: path, ko: "/ko" + path, "x-default": path };
    for (const locale of ["en", "ko"]) {
      const url = urls[locale];
      const { document } = parseHTML(read("build" + url + "index.html"));
      assert.equal(document.documentElement.lang, locale, url);
      assert.equal(document.querySelector("script"), null, `Script on ${url}`);
      assert.equal(document.querySelectorAll("head link[hreflang]").length, 3, url);
      for (const [lang, href] of Object.entries(urls)) {
        const link = document.head.querySelector(`link[rel="alternate"][hreflang="${lang}"]`);
        assert.equal(link?.getAttribute("href"), "https://jeopseon.xiyo.dev" + href, url);
      }
      const other = locale === "en" ? "ko" : "en";
      const toggle = document.querySelector(`header a[hreflang="${other}"]`);
      assert.equal(toggle?.getAttribute("href"), urls[other], url);
      if (locale === "en") {
        for (const el of document.body.querySelectorAll('[lang="ko"]')) el.remove();
        assert.doesNotMatch(document.body.textContent, /\p{Script=Hangul}/u, url);
      } else {
        assert.match(document.querySelector("main").textContent, /\p{Script=Hangul}/u, url);
        if (path === "/docs/changelog/")
          assert(document.body.textContent.includes(ko.only_en), url);
      }
    }
  }
  console.log(
    `Checked ${pages.length} script-free pages (en, ko), language links, lang, hreflang and body text.`,
  );
}

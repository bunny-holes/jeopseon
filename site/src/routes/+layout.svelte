<script lang="ts">
  import "./layout.css";
  import { page } from "$app/state";
  import { m } from "#lib/paraglide/messages.js";
  import {
    baseLocale,
    getLocale,
    locales,
    localizeHref,
    type Locale,
  } from "#lib/paraglide/runtime.js";
  import type { LayoutProps } from "./$types";

  let { children }: LayoutProps = $props();
  const other = getLocale() === "en" ? "ko" : "en";
  const alternate = (locale: Locale) => localizeHref(page.url.pathname, { locale });
  const absolute = (locale: Locale) => new URL(alternate(locale), "https://jeopseon.xiyo.dev").href;
</script>

<svelte:head>
  {#each locales as locale (locale)}
    <link rel="alternate" hreflang={locale} href={absolute(locale)} />
  {/each}
  <link rel="alternate" hreflang="x-default" href={absolute(baseLocale)} />
</svelte:head>

<div id="top" class={["mx-auto max-w-300 px-[max(4vw,16px)] pb-10"]}>
  <header class={["mb-12 flex flex-wrap items-center gap-x-7 gap-y-4 border-b border-hair py-5"]}>
    <a
      href={localizeHref("/")}
      class={["mr-auto flex items-center gap-2 font-display text-xl font-semibold uppercase"]}
    >
      <span class={["size-4 bg-accent cut-br-6"]}></span>{m.name()}
    </a>
    <nav
      aria-label={m.navigation()}
      class={["flex flex-wrap items-center gap-x-5 gap-y-3 text-sm font-semibold"]}
    >
      <a href={localizeHref("/docs/")}>{m.docs()}</a>
      <a href={localizeHref("/docs/changelog/")}>{m.changelog()}</a>
      <a
        class={["cmd cmd-line cut-br-9"]}
        lang={other}
        hreflang={other}
        href={alternate(other)}
        data-sveltekit-reload>{m.language({}, { locale: other })}</a
      >
    </nav>
  </header>
  <main>{@render children()}</main>
  <footer class={["micro mt-16 flex flex-wrap gap-6 border-t border-hair pt-5"]}>
    <span class={["mr-auto"]}>{m.license()}</span>
    <a href="https://github.com/bunny-holes/jeopseon">{m.github()}</a>
    <a href="#top">{m.top()}</a>
  </footer>
</div>

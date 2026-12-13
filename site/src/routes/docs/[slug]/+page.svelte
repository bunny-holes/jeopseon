<script lang="ts">
  import { m } from "#lib/paraglide/messages.js";
  import { getLocale } from "#lib/paraglide/runtime.js";
  import type { PageProps } from "./$types";
  let { data }: PageProps = $props();
</script>

<svelte:head
  ><title>{m.page_title({ title: data.changelog ? m.changelog() : data.document.title })}</title
  ></svelte:head
>
{#if data.changelog && getLocale() === "ko"}
  <p class={["mb-6 border-l-4 border-accent bg-panel p-4"]}>{m.only_en()}</p>
{/if}
<div class={["grid items-start gap-8 lg:grid-cols-[15rem_1fr]"]}>
  <nav
    aria-label={m.on_page()}
    class={["border-t border-ink pt-5 lg:sticky lg:top-5 lg:max-h-[90vh] lg:overflow-y-auto"]}
  >
    <h2 class={["micro mb-4"]}>{m.on_page()}</h2>
    <ul lang={data.changelog ? "en" : getLocale()} class={["space-y-2 text-sm"]}>
      {#each data.document.sections as section (section.id)}
        <li class={[section.nested && "pl-4 text-muted"]}>
          <a href={"#" + section.id}>{section.text}</a>
        </li>
      {/each}
    </ul>
  </nav>
  <article
    lang={data.changelog ? "en" : getLocale()}
    class={["prose bg-panel p-[clamp(1rem,4vw,3rem)] cut-tr-24"]}
  >
    {@html data.document.html}
  </article>
</div>

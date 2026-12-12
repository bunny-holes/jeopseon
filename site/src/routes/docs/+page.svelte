<script lang="ts">
  import { m } from "#lib/paraglide/messages.js";
  import { getLocale, localizeHref } from "#lib/paraglide/runtime.js";
  import type { PageProps } from "./$types";
  let { data }: PageProps = $props();
</script>

<svelte:head><title>{m.page_title({ title: m.docs() })}</title></svelte:head>
<h1>{m.docs()}</h1>
<ul class={["mt-10 divide-y divide-hair border-y border-hair bg-panel"]}>
  {#each data.documents as doc (doc.slug)}
    <li>
      <a class={["block p-6 text-xl hover:bg-panel2"]} href={localizeHref(`/docs/${doc.slug}/`)}
        >{doc.title}</a
      >
    </li>
  {/each}
  <li>
    <a class={["block p-6 text-xl hover:bg-panel2"]} href={localizeHref("/docs/changelog/")}
      >{m.changelog()}
      {#if getLocale() === "ko"}<span class={["mt-2 block text-sm text-muted"]}>{m.only_en()}</span
        >{/if}
    </a>
  </li>
</ul>

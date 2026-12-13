<!-- Adapted from bunny-holes/saseon, site/src/lib/Section.svelte. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  let { id, title, children }: { id: string; title: string; children: Snippet } = $props();
</script>

<section aria-labelledby={id} class={["mt-14"]}>
  <h2
    {id}
    class={[
      "micro mb-5 flex items-center gap-3 text-ink before:size-2 before:bg-accent after:h-px after:flex-1 after:bg-hair",
    ]}
  >
    {title}
  </h2>
  {@render children()}
</section>

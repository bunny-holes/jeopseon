<script lang="ts">
  import { m } from "#lib/paraglide/messages.js";
  import { localizeHref } from "#lib/paraglide/runtime.js";
  import Section from "./Section.view.svelte";
  import type { PageProps } from "./$types";
  let { data }: PageProps = $props();
</script>

<svelte:head>
  <title>{m.home_title()}</title>
  <meta name="description" content={m.description()} />
</svelte:head>

<header class={["grid items-center gap-8 md:grid-cols-[1.25fr_1fr]"]}>
  <div>
    <p class={["micro"]}>{m.version({ version: data.version })}</p>
    <h1
      class={[
        "mt-4 w-fit bg-accent px-[0.24em] py-[0.08em] font-display text-[clamp(2rem,8vw,5.75rem)] leading-none font-semibold text-onaccent uppercase cut-br-24",
      ]}
    >
      {m.name()}
    </h1>
    <p class={["mt-5 flex items-center gap-3 font-medium"]}>
      <span lang="ko">{m.native_name({}, { locale: "ko" })}</span>
      <span class={["h-px w-8 bg-ink"]}></span>
      {m.meaning()}
    </p>
    <p class={["mt-6 max-w-125 text-2xl leading-snug font-medium text-balance"]}>
      {m.description()}
    </p>
    <div class={["mt-7 flex flex-wrap gap-3"]}>
      <a class={["cmd cmd-primary cut-br-9"]} href="#use">{m.use()}</a>
      <a class={["cmd cmd-line"]} href={localizeHref("/docs/")}>{m.read()}</a>
    </div>
  </div>
  <svg aria-hidden="true" class={["mx-auto w-full max-w-110 fill-none"]} viewBox="0 0 400 300">
    <path
      class={["stroke-hair [stroke-dasharray:3_4]"]}
      d="M0 150H400 M200 0V300 M120 70L280 230"
    />
    <circle class={["stroke-ink stroke-2"]} cx="250" cy="200" r="70.71068" />
    <path class={["stroke-ink"]} d="M240 200H260 M250 190V210 M191 159L200 168L209 159" />
    <path class={["stroke-accent stroke-3"]} d="M60 290L340 10" />
    <circle class={["fill-ground stroke-ink"]} cx="200" cy="150" r="11" />
    <circle class={["fill-accent"]} cx="200" cy="150" r="6" />
  </svg>
</header>

<div class={["prose mt-10 max-w-200 border-l-3 border-accent pl-5"]}>{@html data.intro}</div>
<div class={["grid gap-x-12 md:grid-cols-2"]}>
  <Section id="limits" title={data.limits.title}>
    <div class={["prose"]}>{@html data.limits.html}</div>
  </Section>
  <Section id="design" title={data.design.title}>
    <div class={["prose"]}>{@html data.design.html}</div>
  </Section>
</div>
<Section id="modules" title={m.modules()}>
  <div class={["overflow-x-auto"]}>
    <table class={["w-full text-left"]}>
      <thead>
        <tr>
          <th>{m.feature()}</th>
          <th>{m.platform()}</th>
          <th>{m.wraps()}</th>
          <th>{m.implementation()}</th>
        </tr>
      </thead>
      {#each data.modules as module (module.name)}
        <tbody>
          {#each module.rows as row, i (row.platform)}
            <tr>
              {#if i === 0}
                <th scope="rowgroup" rowspan={module.rows.length} class={["min-w-40 max-w-56"]}>
                  <code>{module.name}</code>
                  <span class={["mt-2 block font-normal text-muted"]}>{module.summary}</span>
                </th>
              {/if}
              <td>{row.platform}</td>
              <td>
                {#each row.crates as crate (crate)}
                  <code class={["block whitespace-nowrap"]}>{crate}</code>
                {:else}
                  {m.no_crate()}
                {/each}
              </td>
              <td>{row.kind}</td>
            </tr>
          {/each}
        </tbody>
      {/each}
    </table>
  </div>
</Section>
<Section id="contract" title={m.contract()}>
  <div class={["prose contract"]}>{@html data.contract}</div>
</Section>
<Section id="use" title={m.use()}>
  <div class={["prose"]}>{@html data.use}</div>
</Section>

import { parse } from "smol-toml";
import manifest from "../../../../Cargo.toml?raw";
import { m } from "#lib/paraglide/messages.js";

const sources = import.meta.glob<string>("../../../../src/*.rs", {
  query: "?raw",
  import: "default",
  eager: true,
});
const cargo = parse(manifest);
const pkg = cargo.package;
if (!pkg || typeof pkg !== "object" || !("version" in pkg) || typeof pkg.version !== "string")
  throw new Error("Cargo.toml: missing package.version");
export const version = pkg.version;

/** Read each feature's platform headings and its Wraps or Binds row from the module docs. */
export function modules() {
  const features = cargo.features;
  if (!features || typeof features !== "object" || Array.isArray(features))
    throw new Error("Cargo.toml: missing features");
  const summaries = new Map([
    ["discovery", m.discovery_summary()],
    ["input", m.input_summary()],
    ["remote_desktop", m.remote_desktop_summary()],
    ["tray", m.tray_summary()],
  ]);
  for (const name of summaries.keys()) {
    if (!Object.hasOwn(features, name)) throw new Error(`Cargo.toml: missing feature ${name}`);
  }
  return Object.entries(features).map(([name, deps]) => {
    const file = `src/${name}.rs`;
    const summary = summaries.get(name);
    if (!summary) throw new Error(`Missing module summary for ${name}`);
    const source = sources[`../../../../${file}`];
    if (!source || !Array.isArray(deps))
      throw new Error(`${file}: missing module for Cargo feature`);
    const docs = source.split("\n").filter((line) => line.startsWith("//!"));
    const table = docs
      .filter((line) => line.startsWith("//! |"))
      .map((line) =>
        line
          .split("|")
          .slice(1, -1)
          .map((cell) => cell.trim()),
      );
    const [platforms, , row] = table;
    if (
      !row ||
      row.length !== platforms.length ||
      !["Wraps", "Binds"].includes(row[0]) ||
      row.length < 2
    )
      throw new Error(`${file}: expected a platform table with Wraps or Binds`);
    const rows = platforms.slice(1).map((platform, i) => {
      const cell = row[i + 1];
      const crates = Array.from(cell.matchAll(/`([a-z0-9-]+)`/g), (match) => match[1]);
      const fail = () => {
        throw new Error(`${file}: unknown implementation for ${platform}: ${cell}`);
      };
      if (!platform || crates.some((crate) => !deps.includes("dep:" + crate))) fail();
      if (cell.includes("Error::Unsupported") && platform === "Linux, iOS and the rest")
        return { platform: m.rest(), crates, kind: m.unsupported() };
      if (cell.includes("State::Unsupported") && platform === "Other platforms")
        return { platform: m.other_platforms(), crates, kind: m.unsupported() };
      if (!crates.length) fail();
      const api = cell.split(":")[0];
      const kind = cell.includes("a Rust implementation")
        ? m.rust()
        : cell.includes("a binding to the system's DNS-SD")
          ? m.binding()
          : row[0] === "Binds" &&
              cell.includes(":") &&
              docs.some((line) => line.includes("is a Rust implementation written here"))
            ? m.native({ api })
            : fail();
      return { platform, crates, kind };
    });
    return { name, summary, rows };
  });
}

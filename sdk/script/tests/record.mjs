// Runs every case with Node and writes what it shows. Needed only after a case
// was changed: node sdk/script/tests/record.mjs
import { readdirSync, readFileSync, writeFileSync } from "node:fs";

const folder = new URL("cases/", import.meta.url);
const show = readFileSync(new URL("show.js", import.meta.url), "utf8");

for (const name of readdirSync(folder).filter(name => name.endsWith(".js"))) {
  const out = [];
  new Function("out", show + readFileSync(new URL(name, folder), "utf8"))(out);
  writeFileSync(new URL(name.replace(".js", ".txt"), folder), out.join("\n") + "\n");
  console.log(`${name}: ${out.length} lines`);
}

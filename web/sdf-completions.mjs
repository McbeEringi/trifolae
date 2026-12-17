import { readFileSync, writeFileSync } from "node:fs";

function parameters(text) {
  return text.split(/(?:,\s*|(?<=>)\s+)(?=\w+(?:\[\]|\?)?<)/).flatMap(part => {
    const match = /^(\w+)(\[\])?\??<(.+?)>(?:=(.*))?$/.exec(part.trim());
    if (!match) return [];
    const [, name, array, type, defaultValue] = match;
    return [{ name, type: type + (array ?? ""), defaultValue }];
  });
}

function positionalParameter(name, args) {
  const component = /^(\w+)\[([0-3])\]$/.exec(name);
  const arg = args.find(arg => arg.name === (component?.[1] ?? name));
  if (!arg || !component) return arg ?? null;
  const values = arg.defaultValue?.match(/^\[(.*)\]$/)?.[1].split(",");
  return { name, type: "Num", defaultValue: values?.[Number(component[2])]?.trim() };
}

export function generateSdfCompletions() {
  const reference = readFileSync(new URL("../designs/sdf.md", import.meta.url), "utf8");
  const lines = reference.replace(/<!--[\s\S]*?-->|^```[^\n]*\n[\s\S]*?^```[^\n]*/gm, "").split("\n");
  const entries = new Map();
  let primitiveDimension;
  let methodDimension;
  const signatures = text => [...text.matchAll(/`(\.?\w+|\{\w+(?:,\s*\w+)+\})(\([^\x60]*\)[^\x60]*)`/g)]
    .flatMap(([, names, params]) => {
      const labels = names.startsWith("{") ? names.slice(1, -1).split(/,\s*/) : [names];
      return labels.map(name => name + params.replace(/\\+\|/g, "|"));
    });

  function add(canonical, aliases, description) {
    const map = canonical.match(/\(#\{(.*)\}\)/);
    const args = parameters(map?.[1] ?? canonical.slice(canonical.indexOf("(") + 1, canonical.lastIndexOf(")")));
    for (const signature of [canonical, ...aliases]) {
      const [, dot, label] = /^(\.?)(\w+)\(/.exec(signature);
      const key = dot + label;
      const shorthand = aliases.filter(alias => alias.startsWith(key + "("));
      if (!entries.has(key)) {
        entries.set(key, {
          label, type: dot ? "method" : "function",
          detail: (shorthand.find(alias => alias !== key + "()") ?? signature).slice(key.length),
          results: new Set(),
          variants: new Map(),
        });
      }
      const entry = entries.get(key);
      if (dot) {
        if (label === "linear_extrude" || label === "rotate_extrude") entry.results.add(3);
      } else {
        entry.results.add(primitiveDimension);
      }
      const receiver = dot ? methodDimension : undefined;
      if (!entry.variants.has(receiver)) {
        entry.variants.set(receiver, { receiver, documentation: new Set(), named: new Map(), positional: new Map() });
      }
      const variant = entry.variants.get(receiver);
      const all = [canonical, ...shorthand];
      variant.documentation.add([description, ...new Set(all)].join("\n"));
      if (map && signature === canonical) {
        for (const arg of args) variant.named.set(JSON.stringify(arg), arg);
      } else {
        const ordered = signature.slice(signature.indexOf("(") + 1, signature.lastIndexOf(")"))
          .split(",").map((name, index) => {
            if (!map) return args[index] ?? null;
            return positionalParameter(name.trim(), args);
          });
        variant.positional.set(JSON.stringify(ordered), ordered);
      }
    }
  }

  lines.forEach((line, index) => {
    if (line.startsWith("## ")) {
      primitiveDimension = Number(/^## ([23])Dプリミティブ$/.exec(line)?.[1]) || undefined;
      methodDimension = undefined;
    } else if (line.startsWith("### ")) {
      methodDimension = Number(/^### Sdf([23])$/.exec(line)?.[1]) || undefined;
    } else if (line.startsWith("|")) {
      const columns = line.slice(1, -1).split(/(?<!\\)\|/).map(column => column.trim());
      const canonical = signatures(columns[0]);
      const aliases = columns.length === 3 ? signatures(columns[1]) : [];
      for (const signature of canonical) {
        const prefix = signature.slice(0, signature.indexOf("(") + 1);
        add(signature, canonical.length > 1 ? aliases.filter(alias => alias.startsWith(prefix)) : aliases,
          columns.at(-1));
      }
    } else if (/^`\w+\(/.test(line)) {
      const [canonical] = signatures(line);
      const aliases = signatures(lines[index + 1] ?? "");
      if (canonical && aliases.length) add(canonical, aliases, (lines[index + 2] ?? "").trim());
    }
  });

  const options = Array.from(entries.values(), ({ results, variants, ...entry }) => ({
    ...entry,
    resultDimension: results.size === 1 ? [...results][0] : undefined,
    variants: Array.from(variants.values(), ({ receiver, documentation, named, positional }) => ({
      receiver, info: Array.from(documentation).join("\n\n"),
      named: Array.from(named.values()), positional: Array.from(positional.values()),
    })),
  }));
  writeFileSync(new URL("public/app/sdf-completions.js", import.meta.url),
    `export default ${JSON.stringify(options, null, 2)};\n`);
}

import { rhaiParser } from "./rhai-language.js";

const literalDefault = /^(?:-?\d+(?:\.\d+)?|\[[-\d.,\s]+\])$/;

// Track only delimiters, callees and map keys. Values can contain nested calls.
function argumentPosition(source) {
  const tokens = /\/\/[^\n]*|\/\*|#+(?=")|"(?:\\.|""|[^"\\])*"?|'(?:\\.|[^'\\])*'?|`(?:\\.|[^`])*`?|#\{|[_a-zA-Z]\w*|\S/g;
  const stack = [];
  let previous = "";
  let beforePrevious = "";
  for (let match; (match = tokens.exec(source));) {
    let [token] = match;
    if (token.startsWith("//")) continue;
    if (token === "/*") {
      const comments = /\/\*|\*\//g;
      comments.lastIndex = tokens.lastIndex;
      let depth = 1;
      for (let comment; depth && (comment = comments.exec(source));) {
        depth += comment[0] === "/*" ? 1 : -1;
      }
      if (depth) return null;
      tokens.lastIndex = comments.lastIndex;
      continue;
    }
    if (/^#+$/.test(token)) {
      const end = source.indexOf('"' + token, tokens.lastIndex + 1);
      if (end < 0) return null;
      tokens.lastIndex = end + token.length + 1;
      token = '""';
    }
    const frame = stack.at(-1);
    if (token === "(") {
      const name = /^[_a-zA-Z]\w*$/.test(previous) && beforePrevious !== "fn"
        ? (beforePrevious === "." ? "." : "") + previous : "";
      stack.push({ open: token, name, index: 0 });
    } else if (token === "#{") {
      const name = previous === "(" ? frame?.name : "";
      stack.push({ open: token, name, used: new Set() });
    } else if (token === "[" || token === "{") {
      stack.push({ open: token });
    } else if (token === ")" || token === "]" || token === "}") {
      stack.pop();
    } else if (token === "," && frame?.open === "(") {
      frame.index++;
    } else if (token === ":" && frame?.used && ["#{", ","].includes(beforePrevious)) {
      frame.used.add(previous);
    }
    beforePrevious = previous;
    previous = token;
  }
  const frame = stack.at(-1);
  return frame?.name && (previous === frame.open || previous === ",") ? frame : null;
}

function namedArguments(args, used, hasColon) {
  const fields = Map.groupBy(args, arg => arg.name);
  return [...fields].flatMap(([name, variants]) => {
    if (used.has(name)) return [];
    const choices = new Set(variants.map(arg => arg.defaultValue));
    const value = choices.size === 1 && literalDefault.test(variants[0].defaultValue ?? "")
      ? variants[0].defaultValue : "";
    const detail = [...new Set(variants.map(arg =>
      arg.defaultValue === undefined ? arg.type : `${arg.type} = ${arg.defaultValue}`))].join(" / ");
    return [{ label: name, type: "property", detail, apply: hasColon ? name : `${name}: ${value}` }];
  });
}

function argumentExample(type, defaultValue) {
  const vector = /^Vec([234])$/.exec(type);
  if (vector) return `[${Array(Number(vector[1])).fill(defaultValue ?? 0).join(", ")}]`;
  const matrix = /^Mat([234])$/.exec(type);
  if (matrix) {
    const size = Number(matrix[1]);
    return `[${Array.from({ length: size * size }, (_, i) => i % (size + 1) === 0 ? 1 : 0).join(", ")}]`;
  }
  switch (type) {
    case "Num": return "0";
    case "Uint": return "1";
    case "Num[]": return "[0]";
    case "Vec2[]": return "[[0, 0], [10, 0], [0, 10]]";
    case "HexColor": return '"#fff"';
    case "Color": return "[1, 1, 1, 1]";
    case "SdfN": return "sphere()";
    case "SdfN[]": return "[sphere()]";
    case "fn() -> SdfN": return "|| sphere()";
    default: return null;
  }
}

function positionalArguments(overloads, index) {
  const candidates = new Map();
  for (const overload of overloads) {
    const arg = overload[index];
    if (!arg) continue;
    const hasDefault = literalDefault.test(arg.defaultValue ?? "");
    const detail = `${arg.name} (${arg.type})`;
    if (hasDefault) {
      candidates.set(arg.defaultValue, { label: arg.defaultValue, type: "constant", detail, boost: 10 });
    }
    for (const type of arg.type.split("|")) {
      // A literal default already provides an example for its own type.
      const array = /^(?:Vec|Mat)\d|\[\]$|^Color$/.test(type);
      if (hasDefault && (/^\[/.test(arg.defaultValue) === array)) continue;
      const vectorValue = hasDefault && !arg.defaultValue.startsWith("[") ? arg.defaultValue : undefined;
      const label = argumentExample(type, vectorValue);
      if (label && !candidates.has(label)) {
        candidates.set(label, { label, type: "constant", detail: `${arg.name} (${type})` });
      }
    }
  }
  return [...candidates.values()];
}

function applyCall(view, completion, from, to) {
  const { state } = view;
  const { main } = state.selection;
  const selection = state.selection.constructor;
  const prefix = state.sliceDoc(from, to);
  const transaction = state.changeByRange(range => {
    const start = range.from + from - main.from;
    const end = to === main.from ? range.to : range.from + to - main.from;
    if (range !== main && (start < 0 || state.sliceDoc(start, end) !== prefix)) return { range };

    const [, suffix, opening] = /^(\w*)(\s*\()?/.exec(state.sliceDoc(end));
    const insert = opening ? completion.label : `${completion.label}()`;
    return {
      changes: { from: start, to: end + suffix.length, insert },
      range: selection.cursor(start + completion.label.length + (opening?.length ?? 1)),
    };
  });
  view.dispatch({ ...transaction, scrollIntoView: true, userEvent: "input.complete" });
}

export function withSdfCompletions(options, startCompletion) {
  const apply = (view, completion, from, to) => {
    applyCall(view, completion, from, to);
    if (completion.positional.some(overload => overload[0]) &&
        /^\s*\)/.test(view.state.sliceDoc(view.state.selection.main.from))) {
      startCompletion?.(view);
    }
  };
  const functions = options.filter(option => option.type === "function")
    .map(option => ({ ...option, apply }));
  const methods = options.filter(option => option.type === "method")
    .map(option => ({ ...option, apply }));
  const byName = new Map(options.map(option =>
    [(option.type === "method" ? "." : "") + option.label, option]));
  return {
    ...rhaiParser,
    languageData: {
      ...rhaiParser.languageData,
      autocomplete(context) {
        if (context.tokenBefore(["lineComment", "blockComment", "string", "character"])) return null;

        const prefix = context.matchBefore(/(?:[_a-zA-Z]\w*|-?\d+(?:\.\d*)?)$/);
        const from = prefix?.from ?? context.pos;
        const before = context.state.sliceDoc(Math.max(0, from - 2), from);
        if (before.endsWith("..")) return null;
        if (before.endsWith(".")) return { from, options: methods, validFor: /^\w*$/ };

        const position = argumentPosition(context.state.sliceDoc(0, from));
        const callable = byName.get(position?.name);
        if (callable && position.used && callable.named.length) {
          const lineEnd = context.state.doc.lineAt(context.pos).to;
          const suffix = context.state.sliceDoc(context.pos, lineEnd);
          const [rest, colon] = /^\w*(\s*:)?/.exec(suffix);
          const to = context.pos + (colon ? rest.length - colon.length : rest.length);
          return { from, to, options: namedArguments(callable.named, position.used, colon) };
        }
        if (callable && !position.used) {
          const args = positionalArguments(callable.positional, position.index);
          if (args.length) {
            const suggestions = prefix && /^[_a-zA-Z]/.test(prefix.text) ? [...args, ...functions] : args;
            return { from, options: suggestions };
          }
        }
        if ((!prefix || !/^[_a-zA-Z]/.test(prefix.text)) && !context.explicit) return null;
        return { from, options: functions, validFor: /^\w*$/ };
      },
    },
  };
}

export function completionCommand(keymap, key) {
  return view => {
    // Older bundles expose the keymap facet but not the completion commands.
    const bindings = view.state.facet(keymap).find(map => map.some(binding => binding.key === "Ctrl-Space"));
    return bindings?.find(binding => binding.key === key)?.run(view) ?? false;
  };
}

export function completionTab(keymap, acceptCompletion) {
  return keymap.of([{ key: "Tab", run: acceptCompletion ?? completionCommand(keymap, "Enter") }]);
}

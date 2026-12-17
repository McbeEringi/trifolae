import { rhaiParser } from "./rhai-language.js";

const literalDefault = /^(?:-?\d+(?:\.\d+)?|\[[-\d.,\s]+\])$/;

// Follow the dimension of calls whose result is known from the API metadata.
function scanArguments(source, findCallable) {
  const tokens = /\/\/[^\n]*|\/\*|#+(?=")|"(?:\\.|""|[^"\\])*"?|'(?:\\.|[^'\\])*'?|`(?:\\.|[^`])*`?|#\{|::|[_a-zA-Z]\w*|\S/g;
  const stack = [];
  let previous = "";
  let beforePrevious = "";
  let dimension;
  let memberDimension;
  let calleeReceiver;
  for (let match; (match = tokens.exec(source));) {
    let [token] = match;
    if (token.startsWith("//")) {
      if (tokens.lastIndex === source.length) return null;
      continue;
    }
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
    if (/^["'`]/.test(token) && tokens.lastIndex === source.length &&
        (token.length < 2 || !token.endsWith(token[0]))) return null;
    const frame = stack.at(-1);
    let resultDimension;
    if (token === "(") {
      const name = /^[_a-zA-Z]\w*$/.test(previous) && !["fn", "::"].includes(beforePrevious)
        ? (beforePrevious === "." ? "." : "") + previous : "";
      const callable = findCallable(name, calleeReceiver);
      const result = callable?.resultDimension ?? (name.startsWith(".") && callable ? calleeReceiver : undefined);
      stack.push({ open: token, callable, result, index: 0 });
    } else if (token === "#{") {
      const callable = previous === "(" ? frame?.callable : undefined;
      stack.push({ open: token, callable, used: new Set() });
    } else if (token === "[" || token === "{") {
      stack.push({ open: token });
    } else if (token === ")" || token === "]" || token === "}") {
      if (token === ")" && frame?.open === "(") resultDimension = frame.result;
      stack.pop();
    } else if (token === "," && frame?.open === "(") {
      frame.index++;
    } else if (token === ":" && frame?.used && ["#{", ","].includes(beforePrevious)) {
      frame.used.add(previous);
    }
    calleeReceiver = previous === "." ? memberDimension : undefined;
    memberDimension = token === "." ? dimension : undefined;
    dimension = resultDimension;
    beforePrevious = previous;
    previous = token;
  }
  const frame = stack.at(-1);
  return { memberDimension, position: frame?.callable && (previous === frame.open || previous === ",") ? frame : null };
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

function applyCall(view, completion, from, to, EditorSelection) {
  const { state } = view;
  const { main } = state.selection;
  const prefix = state.sliceDoc(from, to);
  const transaction = state.changeByRange(range => {
    const start = range.from + from - main.from;
    const end = to === main.from ? range.to : range.from + to - main.from;
    if (range !== main && (start < 0 || state.sliceDoc(start, end) !== prefix)) return { range };

    const [, suffix, opening] = /^(\w*)(\s*\()?/.exec(state.sliceDoc(end));
    const insert = opening ? completion.label : `${completion.label}()`;
    return {
      changes: { from: start, to: end + suffix.length, insert },
      range: EditorSelection.cursor(start + completion.label.length + (opening?.length ?? 1)),
    };
  });
  view.dispatch({ ...transaction, scrollIntoView: true, userEvent: "input.complete" });
}

export function createSdfCompletions(options) {
  const callables = new Map([undefined, 2, 3].map(dimension => {
    const entries = new Map();
    for (const option of options) {
      const variants = (option.variants ?? [option]).filter(variant =>
        variant.receiver === undefined || dimension === undefined || variant.receiver === dimension);
      if (!variants.length) continue;
      const key = (option.type === "method" ? "." : "") + option.label;
      entries.set(key, {
        ...option,
        info: variants.map(variant => variant.info).join("\n\n"),
        named: variants.flatMap(variant => variant.named),
        positional: variants.flatMap(variant => variant.positional),
      });
    }
    return [dimension, entries];
  }));
  const functions = [...callables.get(undefined).values()].filter(option => option.type === "function");
  const methods = new Map([...callables].map(([dimension, entries]) =>
    [dimension, [...entries.values()].filter(option => option.type === "method")]));
  const findCallable = (name, receiver) => callables.get(receiver).get(name);
  return (before, after, explicit) => {
    const prefix = /(?:[_a-zA-Z]\w*|-?\d+(?:\.\d*)?)$/.exec(before)?.[0] ?? "";
    const from = before.length - prefix.length;
    const prior = before.slice(0, from);
    const scan = scanArguments(prior, findCallable);
    if (!scan || prior.endsWith("..")) return null;
    if (prior.endsWith(".")) {
      return { from, options: methods.get(scan.memberDimension), kind: "member", validFor: /^\w*$/ };
    }

    const position = scan.position;
    const callable = position?.callable;
    if (callable && position.used && callable.named.length) {
      const [rest, colon] = /^\w*([ \t]*:)?/.exec(after);
      const to = before.length + rest.length - (colon?.length ?? 0);
      return { from, to, options: namedArguments(callable.named, position.used, colon), kind: "named" };
    }
    if (callable && !position.used) {
      const args = positionalArguments(callable.positional, position.index);
      if (args.length) {
        const suggestions = /^[_a-zA-Z]/.test(prefix) ? [...args, ...functions] : args;
        return { from, options: suggestions, kind: "argument" };
      }
    }
    if (!/^[_a-zA-Z]/.test(prefix) && !explicit) return null;
    return { from, options: functions, validFor: /^\w*$/ };
  };
}

export function withSdfCompletions(options, { EditorSelection, startCompletion }) {
  const complete = createSdfCompletions(options);
  const apply = (view, completion, from, to) => {
    applyCall(view, completion, from, to, EditorSelection);
    if (completion.positional.some(overload => overload[0]) &&
        /^\s*\)/.test(view.state.sliceDoc(view.state.selection.main.from))) {
      startCompletion(view);
    }
  };
  return {
    ...rhaiParser,
    languageData: {
      ...rhaiParser.languageData,
      autocomplete(context) {
        if (context.tokenBefore(["lineComment", "blockComment", "string", "character"])) return null;

        const result = complete(context.state.sliceDoc(0, context.pos),
          context.state.sliceDoc(context.pos, context.state.doc.lineAt(context.pos).to), context.explicit);
        if (!result) return null;
        return { ...result, options: result.options.map(option =>
          option.positional ? { ...option, apply } : option) };
      },
    },
  };
}

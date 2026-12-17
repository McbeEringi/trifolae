import { createSdfCompletions } from "./rhai-completion.js";

const kinds = { function: 3, method: 2, property: 10, constant: 21 };

function completionAt(source, params, complete) {
  const { line, character } = params.position;
  const lines = source.split("\n");
  if (line >= lines.length || character > lines[line].length) return null;
  const start = lines.slice(0, line).reduce((offset, text) => offset + text.length + 1, 0);
  const cursor = start + character;
  const after = lines[line].slice(character);
  const completion = complete(source.slice(0, cursor), after, params.context?.triggerKind === 1);
  if (!completion?.options.length) return null;

  const hasCalls = completion.options.some(option => option.positional);
  const [, suffix, opening = ""] = /^(\w*)([ \t]*\()?/.exec(after);
  const existingOpening = hasCalls ? opening : "";
  const end = (completion.to ?? cursor + suffix.length) + existingOpening.length;
  const range = {
    start: { line, character: completion.from - start },
    end: { line, character: end - start },
  };
  const items = completion.options.map(option => {
    const call = Boolean(option.positional);
    const value = option.apply ?? option.label;
    const newText = call
      ? value + (existingOpening ? existingOpening + "$0" : "($0)")
      : value + existingOpening;
    return {
      label: option.label,
      kind: kinds[option.type],
      detail: option.detail,
      documentation: option.info,
      insertTextFormat: call ? 2 : 1,
      sortText: option.boost ? "0" + option.label : undefined,
      textEdit: { range, newText },
    };
  });
  return {
    items,
    existingOpening,
    localOnly: completion.kind === "named"
      || (completion.kind === "argument" && !/^[a-zA-Z_]/.test(source.slice(completion.from, cursor))),
  };
}

// Rhai advertises full document synchronization. Keep the same text for the
// Trifolae-specific parts of textDocument/completion.
export function createLspCompletion(options, respond) {
  const complete = createSdfCompletions(options);
  const documents = new Map();
  const pending = new Map();

  return {
    forward(message) {
      const { id, method, params } = message;
      switch (method) {
        case "textDocument/didOpen":
          documents.set(params.textDocument.uri, params.textDocument.text);
          break;
        case "textDocument/didChange":
          documents.set(params.textDocument.uri, params.contentChanges.at(-1).text);
          break;
        case "textDocument/didClose":
          documents.delete(params.textDocument.uri);
          break;
        case "textDocument/completion": {
          const source = documents.get(params.textDocument.uri);
          const local = source === undefined ? null : completionAt(source, params, complete);
          if (local?.localOnly || (!local && params.context?.triggerCharacter === " ")) {
            respond({ jsonrpc: "2.0", id, result: local?.items ?? null });
            return false;
          }
          if (local) pending.set(id, local);
          break;
        }
        case "$/cancelRequest":
          pending.delete(params.id);
          break;
      }
      return true;
    },
    reply(message) {
      if (message.result?.capabilities?.completionProvider) {
        const provider = message.result.capabilities.completionProvider;
        provider.triggerCharacters = [...new Set([
          ...(provider.triggerCharacters ?? []), "(", ",", "{", " ",
        ])];
      }
      const local = message.method ? undefined : pending.get(message.id);
      if (!local) return message;
      pending.delete(message.id);
      if (message.error) return message;

      const upstream = Array.isArray(message.result) ? message.result : message.result?.items ?? [];
      const labels = new Set(local.items.map(item => item.label));
      const other = upstream.filter(item => !labels.has(item.label) || (item.kind !== 3 && item.kind !== 2));
      const otherLabels = new Set(other.map(item => item.label));
      const items = local.items.filter(item => !otherLabels.has(item.label));
      for (const item of other) {
        const opening = local.existingOpening;
        if (!opening) {
          items.push(item);
          continue;
        }
        const text = item.textEdit?.newText ?? item.insertText ?? item.label;
        const newText = item.insertTextFormat === 2 && text.endsWith("($0)")
          ? text.slice(0, -4) + opening + "$0"
          : text + opening;
        items.push({ ...item, textEdit: { range: local.items[0].textEdit.range, newText } });
      }
      return { ...message, result: items };
    },
  };
}

import { withSdfCompletions } from "./rhai-completion.js";
import completions from "./sdf-completions.js";

export function createRhaiExtensions(cm) {
  const { EditorSelection, StreamLanguage, acceptCompletion, startCompletion, keymap } = cm;
  if (!StreamLanguage) return [];
  return [
    keymap.of([{ key: "Tab", run: acceptCompletion }]),
    StreamLanguage.define(withSdfCompletions(completions, { EditorSelection, startCompletion })),
  ];
}

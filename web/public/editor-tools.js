function addCursorBelow(view, EditorSelection) {
  const { doc, selection } = view.state;
  const cursor = view.moveVertically(selection.main, true);
  if (doc.lineAt(cursor.head).number <= doc.lineAt(selection.main.head).number) return;

  const existing = selection.ranges.findIndex(range => range.from <= cursor.head && cursor.head <= range.to);
  const next = existing === -1
    ? selection.addRange(cursor)
    : EditorSelection.create(selection.ranges, existing);
  view.dispatch({ selection: next, scrollIntoView: true, userEvent: "select" });
}

export function attachEditorTools(toolbar, view, {
  EditorSelection, openSearchPanel, selectNextOccurrence, selectSelectionMatches,
}) {
  const actions = [
    ["#editor-search", openSearchPanel, false],
    ["#editor-add-match", selectNextOccurrence, true],
    ["#editor-select-matches", selectSelectionMatches, true],
    ["#editor-add-cursor-below", target => addCursorBelow(target, EditorSelection), true],
  ];
  for (const [selector, run, focusEditor] of actions) {
    const button = toolbar.querySelector(selector);
    button.hidden = !run;
    if (!run) continue;
    toolbar.hidden = false;
    button.onclick = () => {
      run(view);
      if (focusEditor) view.focus();
    };
  }
  // Keep the selection in the editor while a pointer activates a button.
  toolbar.addEventListener("mousedown", event => event.preventDefault());
}

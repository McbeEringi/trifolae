export function attachEditorTools(toolbar, view, {
  openSearchPanel, selectNextOccurrence, selectSelectionMatches,
}) {
  const actions = [
    ["#editor-search", openSearchPanel, false],
    ["#editor-add-match", selectNextOccurrence, true],
    ["#editor-select-matches", selectSelectionMatches, true],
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

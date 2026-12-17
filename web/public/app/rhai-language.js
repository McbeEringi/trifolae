const keywords = new Set((
  "let const if else switch do while loop for in continue break " +
  "fn private return throw try catch import export as"
).split(" "));
const number = /^(?:0[xX][\da-fA-F][\da-fA-F_]*|0[bB][01][01_]*|0[oO][0-7][0-7_]*|\d[\d_]*(?:\.(?:\d[\d_]*|(?![.\w])))?(?:[eE][+-]?\d[\d_]*)?)/;

function blockComment(stream, state) {
  while (!stream.eol() && state.commentDepth > 0) {
    if (stream.match("/*")) state.commentDepth++;
    else if (stream.match("*/")) state.commentDepth--;
    else stream.next();
  }
  return "blockComment";
}

function quoted(stream, state) {
  const quote = state.quote;
  while (!stream.eol()) {
    if (quote === "`") {
      if (stream.match("``") || stream.match("\\${")) continue;
      if (stream.match("${")) {
        state.interpolations.push(1);
        state.quote = "";
        return "string";
      }
    }
    if (quote === '"' && stream.match('""')) continue;
    if (stream.match(quote)) {
      state.quote = "";
      return quote === "'" ? "character" : "string";
    }
    if ((quote === '"' || quote === "'") && stream.eat("\\")) {
      if (stream.eol() && quote === '"') return "string";
    }
    stream.next();
  }
  if (quote === '"' || quote === "'") state.quote = "";
  return quote === "'" ? "character" : "string";
}

export const rhaiParser = {
  languageData: {
    commentTokens: { line: "//", block: { open: "/*", close: "*/" } },
  },
  startState() {
    return { commentDepth: 0, quote: "", interpolations: [] };
  },
  token(stream, state) {
    if (state.commentDepth) return blockComment(stream, state);
    if (state.quote) return quoted(stream, state);
    if (stream.eatSpace()) return null;
    if (stream.match("//")) {
      stream.skipToEnd();
      return "lineComment";
    }
    if (stream.match("/*")) {
      state.commentDepth = 1;
      return blockComment(stream, state);
    }

    const raw = stream.match(/^#+"/);
    if (raw) {
      state.quote = '"' + raw[0].slice(0, -1);
      return quoted(stream, state);
    }
    if (stream.eat(/["'`]/)) {
      state.quote = stream.current();
      return quoted(stream, state);
    }

    const depth = state.interpolations.length - 1;
    if (stream.match("#{") || stream.eat("{")) {
      if (depth >= 0) state.interpolations[depth]++;
      return "brace";
    }
    if (stream.eat("}")) {
      if (depth >= 0 && --state.interpolations[depth] === 0) {
        state.interpolations.pop();
        state.quote = "`";
      }
      return "brace";
    }

    if (stream.match(number)) return "number";
    const identifier = stream.match(/^[_a-zA-Z][_a-zA-Z0-9]*/);
    if (identifier) {
      const word = identifier[0];
      if (word === "true" || word === "false") return "bool";
      if (word === "this" || word === "global") return "self";
      if (keywords.has(word)) return "keyword";
      return stream.match(/^\s*\(/, false) ? "variableName.function" : "variableName";
    }
    if (stream.match(/^::|^\.\.=|^\.\.|^\?\.|^\?\[/)) return "operator";
    if (stream.eat(/[+*/%=!<>&|^~?-]/)) return "operator";
    stream.next();
    return null;
  },
};

// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Small TOML scanners for the flat policy files the ratchet owns.
//
// These helpers understand quoted strings, escapes, comments and nested
// brackets. They intentionally do not implement all of TOML: they only need to
// split the arrays and tables that carry policy exceptions.

const QUOTE = '"';
const APOSTROPHE = "'";
const ESCAPE = "\\";
const HASH = "#";
const COMMA = ",";
const NEWLINE = "\n";
const OPENING_BRACKET = "[";
const CLOSING_BRACKET = "]";
const OPENING_BRACE = "{";
const CLOSING_BRACE = "}";
const OPENING_PAREN = "(";
const CLOSING_PAREN = ")";
const NOT_FOUND = -1;
const ESCAPE_LENGTH = 2;

export function skipQuoted(text: string, index: number): number {
  const quote = text.charAt(index);
  if (quote !== QUOTE && quote !== APOSTROPHE) {
    return index + 1;
  }
  let cursor = index + 1;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    if (char === quote) {
      return cursor + 1;
    }
    if (quote === QUOTE && char === ESCAPE) {
      cursor += ESCAPE_LENGTH;
      continue;
    }
    cursor += 1;
  }
  return text.length;
}

/// Find the closing delimiter in TOML or Rust that has already been stripped.
export function matchingDelimiter(
  text: string,
  openIndex: number,
  openChar: string,
  closeChar: string,
  syntax: "toml" | "rust" = "toml",
): number {
  let depth = 0;
  let cursor = openIndex;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    if (syntax === "toml" && (char === QUOTE || char === APOSTROPHE)) {
      cursor = skipQuoted(text, cursor);
      continue;
    }
    if (syntax === "toml" && char === HASH) {
      const newline = text.indexOf(NEWLINE, cursor);
      cursor = newline === NOT_FOUND ? text.length : newline;
      continue;
    }
    if (char === openChar) {
      depth += 1;
    } else if (char === closeChar) {
      depth -= 1;
      if (depth === 0) {
        return cursor;
      }
    }
    cursor += 1;
  }
  return NOT_FOUND;
}

interface TomlEntryState {
  depth: number;
  count: number;
  hasValue: boolean;
  quote: string;
  escaped: boolean;
  comment: boolean;
}

function consumeTomlEntry(state: TomlEntryState, char: string): void {
  if (state.comment) {
    state.comment = char !== NEWLINE;
    return;
  }
  if (state.escaped) {
    state.escaped = false;
    return;
  }
  if (state.quote !== "") {
    if (char === state.quote) {
      state.quote = "";
    } else if (state.quote === QUOTE && char === ESCAPE) {
      state.escaped = true;
    }
    return;
  }
  if (char === QUOTE || char === APOSTROPHE) {
    state.quote = char;
    state.hasValue = true;
    return;
  }
  if (char === HASH) {
    state.comment = true;
    return;
  }
  if (
    char === OPENING_BRACKET ||
    char === OPENING_BRACE ||
    char === OPENING_PAREN
  ) {
    state.depth += 1;
    state.hasValue = true;
    return;
  }
  if (
    char === CLOSING_BRACKET ||
    char === CLOSING_BRACE ||
    char === CLOSING_PAREN
  ) {
    state.depth -= 1;
    return;
  }
  if (char === COMMA && state.depth === 0) {
    if (state.hasValue) {
      state.count += 1;
    }
    state.hasValue = false;
    return;
  }
  if (!/\s/.test(char)) {
    state.hasValue = true;
  }
}

/// Locate top-level TOML entries outside comments and nested values.
export function locatedEntries(body: string): { readonly text: string; readonly offset: number }[] {
  const state: TomlEntryState = {
    depth: 0,
    count: 0,
    hasValue: false,
    quote: "",
    escaped: false,
    comment: false,
  };
  const entries: { text: string; offset: number }[] = [];
  let start = 0;
  for (let index = 0; index < body.length; index += 1) {
    const wasEmpty = !state.hasValue;
    consumeTomlEntry(state, body.charAt(index));
    if (wasEmpty && state.hasValue) {
      start = index;
    }
    if (state.count > entries.length) {
      entries.push({ text: body.slice(start, index).trim(), offset: start });
    }
  }
  if (state.hasValue) {
    entries.push({ text: body.slice(start).trim(), offset: start });
  }
  return entries;
}

export function topLevelEntries(body: string): string[] {
  return locatedEntries(body).map(({ text }) => text);
}

/// Count each top-level array value once, including inline tables.
export function countTopLevelEntries(body: string): number {
  return locatedEntries(body).length;
}

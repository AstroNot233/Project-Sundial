// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Rust comment and string blanking for code-only debt counts.
//
// A debt pattern is only debt when it appears in code. Comments and string
// literals are replaced with spaces before counting, while newlines are
// preserved so match offsets still map to the original source line.

const QUOTE = '"';
const APOSTROPHE = "'";
const SLASH = "/";
const STAR = "*";
const BACKSLASH = "\\";
const NEWLINE = "\n";
const SPACE = " ";
const EMPTY = "";
const NEXT_CHARACTER = 1;
const TWO_CHARACTERS = 2;
const OPENING_QUOTE = 1;
const NOT_FOUND = -1;
const HEX_ESCAPE_LENGTH = 3;

function charAt(text: string, index: number): string {
  return text.charAt(index);
}

function isIdentifierChar(char: string): boolean {
  return char !== EMPTY && /[A-Za-z0-9_]/.test(char);
}

function blank(output: string[], from: number, to: number): void {
  for (let index = from; index < to; index += 1) {
    if (output[index] !== NEWLINE) {
      output[index] = SPACE;
    }
  }
}

/// The end offset of a raw string starting at `start`, or `null`.
///
/// Handles `r"..."`, `r#"..."#`, `br#"..."#` and `cr#"..."#`. The prefix must
/// not continue an identifier so `error` is not mistaken for `err` + `or`.
function rawStringEnd(text: string, start: number): number | null {
  if (isIdentifierChar(charAt(text, start - NEXT_CHARACTER))) {
    return null;
  }
  const first = charAt(text, start);
  const second = charAt(text, start + NEXT_CHARACTER);
  let cursor: number;
  if (first === "r") {
    cursor = start + NEXT_CHARACTER;
  } else if ((first === "b" || first === "c") && second === "r") {
    cursor = start + TWO_CHARACTERS;
  } else {
    return null;
  }
  let hashes = 0;
  while (charAt(text, cursor) === "#") {
    hashes += 1;
    cursor += 1;
  }
  if (charAt(text, cursor) !== QUOTE) {
    return null;
  }
  const closing = QUOTE + "#".repeat(hashes);
  const close = text.indexOf(closing, cursor + OPENING_QUOTE);
  if (close === NOT_FOUND) {
    return text.length;
  }
  return close + closing.length;
}

function stringEnd(text: string, start: number): number {
  let cursor = start + OPENING_QUOTE;
  while (cursor < text.length) {
    const char = charAt(text, cursor);
    if (char === BACKSLASH) {
      cursor += TWO_CHARACTERS;
      continue;
    }
    if (char === QUOTE) {
      return cursor + OPENING_QUOTE;
    }
    cursor += 1;
  }
  return text.length;
}

function blockCommentEnd(text: string, start: number): number {
  let depth = 1;
  let cursor = start + TWO_CHARACTERS;
  while (cursor < text.length) {
    const char = charAt(text, cursor);
    const next = charAt(text, cursor + NEXT_CHARACTER);
    if (char === SLASH && next === STAR) {
      depth += 1;
      cursor += TWO_CHARACTERS;
      continue;
    }
    if (char === STAR && next === SLASH) {
      depth -= 1;
      cursor += TWO_CHARACTERS;
      if (depth === 0) {
        return cursor;
      }
      continue;
    }
    cursor += 1;
  }
  return text.length;
}

/// The end offset of a character literal, or `null` for a lifetime.
///
/// Lifetimes and char literals both start with an apostrophe. Only a literal
/// has a closing apostrophe after exactly one character or escape.
function charLiteralEnd(text: string, start: number): number | null {
  let cursor = start + OPENING_QUOTE;
  if (cursor >= text.length) {
    return null;
  }
  if (charAt(text, cursor) === BACKSLASH) {
    cursor += 1;
    const escape = charAt(text, cursor);
    if (escape === "u" && charAt(text, cursor + NEXT_CHARACTER) === "{") {
      const close = text.indexOf("}", cursor + TWO_CHARACTERS);
      if (close === NOT_FOUND) {
        return null;
      }
      cursor = close + 1;
    } else if (escape === "x") {
      cursor += HEX_ESCAPE_LENGTH;
    } else {
      cursor += 1;
    }
  } else {
    const codePoint = text.codePointAt(cursor);
    if (codePoint === undefined) {
      return null;
    }
    cursor += String.fromCodePoint(codePoint).length;
  }
  return charAt(text, cursor) === APOSTROPHE ? cursor + OPENING_QUOTE : null;
}

/// Blank comments and string/char literal contents while preserving offsets.
export function stripRust(text: string): string {
  const output = text.split(EMPTY);
  let cursor = 0;
  while (cursor < text.length) {
    const char = charAt(text, cursor);
    const next = charAt(text, cursor + NEXT_CHARACTER);
    if (char === SLASH && next === SLASH) {
      const newline = text.indexOf(NEWLINE, cursor);
      const end = newline === NOT_FOUND ? text.length : newline;
      blank(output, cursor, end);
      cursor = end;
      continue;
    }
    if (char === SLASH && next === STAR) {
      const end = blockCommentEnd(text, cursor);
      blank(output, cursor, end);
      cursor = end;
      continue;
    }
    const rawEnd = rawStringEnd(text, cursor);
    if (rawEnd !== null) {
      blank(output, cursor, rawEnd);
      cursor = rawEnd;
      continue;
    }
    if (char === QUOTE) {
      const end = stringEnd(text, cursor);
      blank(output, cursor, end);
      cursor = end;
      continue;
    }
    if (char === APOSTROPHE) {
      const end = charLiteralEnd(text, cursor);
      if (end !== null) {
        blank(output, cursor, end);
        cursor = end;
        continue;
      }
    }
    cursor += 1;
  }
  return output.join(EMPTY);
}

/// The 1-based line containing `index`.
export function lineAt(text: string, index: number): number {
  let line = 1;
  for (let cursor = 0; cursor < index; cursor += 1) {
    if (charAt(text, cursor) === NEWLINE) {
      line += 1;
    }
  }
  return line;
}

/// The line numbers of every match of `source` in `text`.
export function findLines(
  text: string,
  source: string,
  flags = "g",
): number[] {
  const pattern = new RegExp(source, flags.includes("g") ? flags : `${flags}g`);
  const lines: number[] = [];
  for (const match of text.matchAll(pattern)) {
    lines.push(lineAt(text, match.index));
  }
  return lines;
}

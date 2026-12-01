// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// TypeScript comment and literal blanking for code-only test counts.
//
// Comment, string, template and regex literal contents are replaced with
// spaces before counting, while newlines are preserved so match offsets still
// map to the original source line.

const BACKSLASH = "\\";
const BACKTICK = "`";
const BLOCK_COMMENT_CLOSE = "*/";
const CLOSING_BRACE = "}";
const DOUBLE_QUOTE = '"';
const EMPTY = "";
const NEWLINE = "\n";
const NEXT_CHARACTER = 1;
const NO_MATCH = -1;
const OPENING_BRACE = "{";
const REGEX_CLOSE = "]";
const REGEX_OPEN = "[";
const REGEX_KEYWORDS = new Set([
  "await",
  "case",
  "delete",
  "do",
  "else",
  "in",
  "instanceof",
  "new",
  "of",
  "return",
  "throw",
  "typeof",
  "void",
  "yield",
]);
const REGEX_PRECEDERS = new Set([
  "(",
  "[",
  "{",
  ",",
  ";",
  ":",
  "=",
  "!",
  "&",
  "|",
  "?",
  "+",
  "-",
  "*",
  "%",
  "^",
  "~",
  "<",
  ">",
]);
const SINGLE_QUOTE = "'";
const SLASH = "/";
const SPACE = " ";
const STAR = "*";
const TWO_CHARACTERS = 2;

function blank(output: string[], from: number, to: number): void {
  for (let index = from; index < to; index += 1) {
    if (output[index] !== NEWLINE) {
      output[index] = SPACE;
    }
  }
}

function quotedEnd(text: string, start: number): number {
  const quote = text.charAt(start);
  let cursor = start + NEXT_CHARACTER;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    if (char === BACKSLASH) {
      cursor += TWO_CHARACTERS;
      continue;
    }
    if (char === quote) {
      return cursor + NEXT_CHARACTER;
    }
    cursor += NEXT_CHARACTER;
  }
  return text.length;
}

function blockCommentEnd(text: string, start: number): number {
  const close = text.indexOf(
    BLOCK_COMMENT_CLOSE,
    start + TWO_CHARACTERS,
  );
  return close === NO_MATCH ? text.length : close + TWO_CHARACTERS;
}

function regexCanStart(text: string, start: number): boolean {
  let cursor = start - NEXT_CHARACTER;
  while (cursor >= 0 && /\s/.test(text.charAt(cursor))) {
    cursor -= NEXT_CHARACTER;
  }
  if (cursor < 0) {
    return true;
  }
  if (REGEX_PRECEDERS.has(text.charAt(cursor))) {
    return true;
  }
  if (!/[A-Za-z0-9_$]/.test(text.charAt(cursor))) {
    return false;
  }
  const end = cursor + NEXT_CHARACTER;
  while (cursor >= 0 && /[A-Za-z0-9_$]/.test(text.charAt(cursor))) {
    cursor -= NEXT_CHARACTER;
  }
  return REGEX_KEYWORDS.has(text.slice(cursor + NEXT_CHARACTER, end));
}

function regexEnd(text: string, start: number): number {
  let inClass = false;
  let cursor = start + NEXT_CHARACTER;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    if (char === BACKSLASH) {
      cursor += TWO_CHARACTERS;
      continue;
    }
    if (char === REGEX_OPEN) {
      inClass = true;
    } else if (char === REGEX_CLOSE) {
      inClass = false;
    } else if (char === NEWLINE) {
      return cursor;
    } else if (char === SLASH && !inClass) {
      cursor += NEXT_CHARACTER;
      while (/[A-Za-z]/.test(text.charAt(cursor))) {
        cursor += NEXT_CHARACTER;
      }
      return cursor;
    }
    cursor += NEXT_CHARACTER;
  }
  return text.length;
}

function interpolationEnd(text: string, start: number): number {
  let depth = 1;
  let cursor = start;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    const next = text.charAt(cursor + NEXT_CHARACTER);
    if (char === SLASH && next === SLASH) {
      const newline = text.indexOf(NEWLINE, cursor);
      cursor = newline === NO_MATCH ? text.length : newline;
      continue;
    }
    if (char === SLASH && next === STAR) {
      cursor = blockCommentEnd(text, cursor);
      continue;
    }
    if (char === SLASH && regexCanStart(text, cursor)) {
      cursor = regexEnd(text, cursor);
      continue;
    }
    if (char === SINGLE_QUOTE || char === DOUBLE_QUOTE) {
      cursor = quotedEnd(text, cursor);
      continue;
    }
    if (char === BACKTICK) {
      cursor = templateEnd(text, cursor);
      continue;
    }
    if (char === OPENING_BRACE) {
      depth += 1;
    } else if (char === CLOSING_BRACE) {
      depth -= 1;
      if (depth === 0) {
        return cursor + NEXT_CHARACTER;
      }
    }
    cursor += NEXT_CHARACTER;
  }
  return text.length;
}

function templateEnd(text: string, start: number): number {
  let cursor = start + NEXT_CHARACTER;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    const next = text.charAt(cursor + NEXT_CHARACTER);
    if (char === BACKSLASH) {
      cursor += TWO_CHARACTERS;
      continue;
    }
    if (char === BACKTICK) {
      return cursor + NEXT_CHARACTER;
    }
    if (char === "$" && next === OPENING_BRACE) {
      cursor = interpolationEnd(text, cursor + TWO_CHARACTERS);
      continue;
    }
    cursor += NEXT_CHARACTER;
  }
  return text.length;
}

/// Blank comments and string/template literal contents while preserving offsets.
export function stripTypeScript(text: string): string {
  const output = text.split(EMPTY);
  let cursor = 0;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    const next = text.charAt(cursor + NEXT_CHARACTER);
    if (char === SLASH && next === SLASH) {
      const newline = text.indexOf(NEWLINE, cursor);
      const end = newline === NO_MATCH ? text.length : newline;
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
    if (char === SLASH && regexCanStart(text, cursor)) {
      const end = regexEnd(text, cursor);
      blank(output, cursor, end);
      cursor = end;
      continue;
    }
    if (char === SINGLE_QUOTE || char === DOUBLE_QUOTE) {
      const end = quotedEnd(text, cursor);
      blank(output, cursor, end);
      cursor = end;
      continue;
    }
    if (char === BACKTICK) {
      const end = templateEnd(text, cursor);
      blank(output, cursor, end);
      cursor = end;
      continue;
    }
    cursor += NEXT_CHARACTER;
  }
  return output.join(EMPTY);
}

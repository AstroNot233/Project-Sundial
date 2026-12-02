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
const OPENING_PAREN = "(";
const REGEX_CLOSE = "]";
const REGEX_OPEN = "[";
const CLOSING_PAREN = ")";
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
const CONTROL_FLOW_KEYWORDS = new Set(["for", "if", "while", "with"]);
const LESS_THAN = "<";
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
  if (text.charAt(start - NEXT_CHARACTER) === LESS_THAN) {
    return false;
  }
  let cursor = start - NEXT_CHARACTER;
  while (cursor >= 0 && /\s/.test(text.charAt(cursor))) {
    cursor -= NEXT_CHARACTER;
  }
  if (cursor < 0) {
    return true;
  }
  if (
    text.charAt(cursor) === CLOSING_PAREN &&
    closesControlFlowCondition(text, cursor)
  ) {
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

function closesControlFlowCondition(text: string, closeIndex: number): boolean {
  let depth = 0;
  let cursor = closeIndex;
  while (cursor >= 0) {
    const char = text.charAt(cursor);
    if (char === CLOSING_PAREN) {
      depth += 1;
    } else if (char === OPENING_PAREN) {
      depth -= 1;
      if (depth === 0) {
        return CONTROL_FLOW_KEYWORDS.has(wordBefore(text, cursor));
      }
    }
    cursor -= NEXT_CHARACTER;
  }
  return false;
}

function wordBefore(text: string, index: number): string {
  let cursor = index - NEXT_CHARACTER;
  while (cursor >= 0 && /\s/.test(text.charAt(cursor))) {
    cursor -= NEXT_CHARACTER;
  }
  const end = cursor + NEXT_CHARACTER;
  while (cursor >= 0 && /[A-Za-z]/.test(text.charAt(cursor))) {
    cursor -= NEXT_CHARACTER;
  }
  return text.slice(cursor + NEXT_CHARACTER, end);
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

function blankLineComment(output: string[], text: string, start: number): number {
  const newline = text.indexOf(NEWLINE, start);
  const end = newline === NO_MATCH ? text.length : newline;
  blank(output, start, end);
  return end;
}

function blankBlockComment(output: string[], text: string, start: number): number {
  const end = blockCommentEnd(text, start);
  blank(output, start, end);
  return end;
}

function blankRegex(output: string[], text: string, start: number): number {
  const end = regexEnd(text, start);
  blank(output, start, end);
  return end;
}

function blankQuoted(output: string[], text: string, start: number): number {
  const end = quotedEnd(text, start);
  blank(output, start, end);
  return end;
}

function blankInterpolation(
  output: string[],
  text: string,
  start: number,
): number {
  let depth = 1;
  let cursor = start;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    const next = text.charAt(cursor + NEXT_CHARACTER);
    if (char === SLASH && next === SLASH) {
      cursor = blankLineComment(output, text, cursor);
      continue;
    }
    if (char === SLASH && next === STAR) {
      cursor = blankBlockComment(output, text, cursor);
      continue;
    }
    if (char === SLASH && regexCanStart(text, cursor)) {
      cursor = blankRegex(output, text, cursor);
      continue;
    }
    if (char === SINGLE_QUOTE || char === DOUBLE_QUOTE) {
      cursor = blankQuoted(output, text, cursor);
      continue;
    }
    if (char === BACKTICK) {
      cursor = blankTemplate(output, text, cursor);
      continue;
    }
    if (char === OPENING_BRACE) {
      depth += 1;
    } else if (char === CLOSING_BRACE) {
      depth -= 1;
      if (depth === 0) {
        blank(output, cursor, cursor + NEXT_CHARACTER);
        return cursor + NEXT_CHARACTER;
      }
    }
    cursor += NEXT_CHARACTER;
  }
  return text.length;
}

function blankTemplate(output: string[], text: string, start: number): number {
  blank(output, start, start + NEXT_CHARACTER);
  let cursor = start + NEXT_CHARACTER;
  let literalStart = cursor;
  while (cursor < text.length) {
    const char = text.charAt(cursor);
    const next = text.charAt(cursor + NEXT_CHARACTER);
    if (char === BACKSLASH) {
      cursor += TWO_CHARACTERS;
      continue;
    }
    if (char === BACKTICK) {
      const end = cursor + NEXT_CHARACTER;
      blank(output, literalStart, end);
      return end;
    }
    if (char === "$" && next === OPENING_BRACE) {
      blank(output, literalStart, cursor + TWO_CHARACTERS);
      cursor = blankInterpolation(output, text, cursor + TWO_CHARACTERS);
      literalStart = cursor;
      continue;
    }
    cursor += NEXT_CHARACTER;
  }
  blank(output, literalStart, text.length);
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
      cursor = blankLineComment(output, text, cursor);
      continue;
    }
    if (char === SLASH && next === STAR) {
      cursor = blankBlockComment(output, text, cursor);
      continue;
    }
    if (char === SLASH && regexCanStart(text, cursor)) {
      cursor = blankRegex(output, text, cursor);
      continue;
    }
    if (char === SINGLE_QUOTE || char === DOUBLE_QUOTE) {
      cursor = blankQuoted(output, text, cursor);
      continue;
    }
    if (char === BACKTICK) {
      cursor = blankTemplate(output, text, cursor);
      continue;
    }
    cursor += NEXT_CHARACTER;
  }
  return output.join(EMPTY);
}

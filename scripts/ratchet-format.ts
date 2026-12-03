// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import type { Offender } from "./ratchet-types.ts";

const NO_DELTA = "—";

export function formatDelta(delta: number | null): string {
  if (delta === null) {
    return NO_DELTA;
  }
  if (delta > 0) {
    return `+${String(delta)}`;
  }
  return String(delta);
}

export function formatOffender(offender: Offender): string {
  const location =
    offender.line === undefined
      ? offender.path
      : `${offender.path}:${String(offender.line)}`;
  return offender.detail === undefined
    ? location
    : `${location} (${offender.detail})`;
}

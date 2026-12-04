// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

/// A source location explaining why a metric changed.
export interface Offender {
  readonly path: string;
  readonly line?: number;
  readonly detail?: string;
  readonly subject?: string;
}

/// The measured value of one ratchet metric.
export interface MetricValue {
  readonly actual: number;
  readonly offenders: readonly Offender[];
}

/// Whether larger or smaller values are better for a metric.
export type Direction = "ceiling" | "floor";

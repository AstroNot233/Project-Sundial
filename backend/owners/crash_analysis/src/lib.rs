// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Bounded, local evidence-based diagnosis of abnormal Minecraft runs.
#![forbid(unsafe_code)]

mod analyzers;
mod budget;
mod hs_err;
mod input;
mod log;
mod redact;
mod report;
mod resolve;
mod rules;
pub use budget::{Candidate, Limits, Selected, select};
pub use hs_err::JvmFatalError;
pub use input::*;
pub use log::LogEvent;
pub use redact::{RedactionCounts, Redactor};
pub use report::{CrashReport, ExceptionChain, Throwable};
pub use resolve::analyze;

#[cfg(test)]
#[path = "../../../../tests/backend/owners/crash_analysis/src/lib.rs"]
mod tests;

// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

mod candidates;
mod downloads;

pub use candidates::{CandidateError, CandidateScope, VersionCandidate, candidates};
pub use downloads::{DownloadSource, primary_file};

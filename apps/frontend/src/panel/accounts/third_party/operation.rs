// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Translates the account worker's sign-in result for the profile choice form.

use axlauncher_core::desktop::accounts::{Action, DesktopAccounts, Reply, SignInCommit};

use super::{Outcome, ProfileChoice, ResultState};

pub(super) async fn run(
    action: Action,
    service: &DesktopAccounts,
    commit: &SignInCommit,
) -> ResultState {
    match service
        .sign_in(action, commit, |reply| {
            if matches!(reply, Reply::Saving) {
                commit.confirm_commit();
            }
        })
        .await
        .map_err(|error| error.to_string())?
    {
        Some(Reply::Snapshot { snapshot, .. }) => Ok(Outcome::Saved(snapshot)),
        Some(Reply::Profiles { choice, profiles }) if commit.is_pending() => {
            Ok(Outcome::Profiles(ProfileChoice {
                id: choice,
                profiles,
            }))
        }
        Some(Reply::Profiles { choice, .. }) => {
            service.discard_choice(choice);
            Ok(Outcome::Cancelled)
        }
        None => Ok(Outcome::Cancelled),
        _ => Err("The account worker sent an invalid sign-in result.".into()),
    }
}

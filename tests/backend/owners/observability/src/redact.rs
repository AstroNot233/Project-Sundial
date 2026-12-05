// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::{Secret, redact, redact_url};

#[test]
fn borrowed_and_owned_secrets_never_format_their_value() {
    let borrowed = redact("token-from-environment");
    let owned = Secret::new("token-from-file".to_owned());

    assert_eq!(format!("{borrowed}"), "[REDACTED]");
    assert_eq!(format!("{borrowed:?}"), "[REDACTED]");
    assert_eq!(format!("{owned}"), "[REDACTED]");
    assert_eq!(format!("{owned:?}"), "[REDACTED]");
    assert_eq!(owned.expose(), "token-from-file");
}

#[test]
fn url_summary_omits_user_info_path_query_and_fragment() {
    let url = "https://user:url-credential-fixture@example.com:8443/private/token?api_key=query-value#fragment";
    let rendered = format!("{}", redact_url(url));

    assert_eq!(rendered, "https://example.com:8443");
    assert!(!rendered.contains("user"));
    assert!(!rendered.contains("url-credential-fixture"));
    assert!(!rendered.contains("private"));
    assert!(!rendered.contains("api_key"));
    assert!(!rendered.contains("query-value"));
    assert!(!rendered.contains("fragment"));
}

#[test]
fn invalid_urls_do_not_echo_the_input() {
    let rendered = format!("{}", redact_url("not a url with secret"));
    assert_eq!(rendered, "<invalid-url>");
    assert!(!rendered.contains("secret"));
}

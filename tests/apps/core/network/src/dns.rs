// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use hickory_proto::rr::{
    Record,
    rdata::{A, AAAA, CNAME},
};

fn name(value: &str) -> Name {
    Name::from_ascii(value).unwrap()
}

fn response(question: &Query) -> Message {
    let mut response = Message::new(0, MessageType::Response, OpCode::Query);
    response.add_query(question.clone());
    response
}

#[test]
fn local_suffixes_match_domain_boundaries() {
    let resolver = DohResolver::new(DohConfig {
        upstreams: Vec::new(),
        system_suffixes: vec![".Private.Example.".into()],
    })
    .unwrap();

    assert!(resolver.0.uses_system_dns("router"));
    assert!(resolver.0.uses_system_dns("printer.local"));
    assert!(resolver.0.uses_system_dns("host.localhost"));
    assert!(resolver.0.uses_system_dns("home.arpa"));
    assert!(!resolver.0.uses_system_dns("not-home.arpa"));
    assert!(resolver.0.uses_system_dns("private.example"));
    assert!(resolver.0.uses_system_dns("host.private.example"));
    assert!(!resolver.0.uses_system_dns("unprivate.example"));
    assert!(!resolver.0.uses_system_dns("private.example.com"));
}

#[test]
fn an_answer_from_a_third_upstream_survives_two_earlier_failures() {
    let address = "192.0.2.17:0".parse::<SocketAddr>().unwrap();
    let lookups = [
        None,
        None,
        Some(Answer {
            addresses: vec![address],
            ttl: 15,
        }),
    ];

    let answer = futures::executor::block_on(first_answer(lookups.map(std::future::ready)));

    assert_eq!(answer.unwrap().addresses, [address]);
}

#[test]
fn aliases_resolve_to_the_right_address_family_with_the_shortest_ttl() {
    let domain = name("test.example.");
    let alias = name("other.example.");
    let question = Query::query(domain.clone(), RecordType::A);
    let mut response = response(&question);
    response.answers.extend([
        Record::from_rdata(domain, 15, RData::CNAME(CNAME(alias.clone()))),
        Record::from_rdata(
            alias.clone(),
            300,
            RData::A(A("192.0.2.17".parse().unwrap())),
        ),
        Record::from_rdata(alias, 2, RData::AAAA(AAAA("2001:db8::1".parse().unwrap()))),
        Record::from_rdata(
            name("unrelated.example."),
            1,
            RData::A(A("192.0.2.99".parse().unwrap())),
        ),
    ]);

    let answer = decode(response, &question).unwrap();

    assert_eq!(
        answer.addresses,
        ["192.0.2.17:0".parse::<SocketAddr>().unwrap()]
    );
    assert_eq!(answer.ttl, 15);
}

#[test]
fn an_error_response_cannot_win_a_race() {
    let domain = name("test.example.");
    let question = Query::query(domain.clone(), RecordType::A);
    let mut response = response(&question);
    response.metadata.response_code = ResponseCode::ServFail;
    response.answers.push(Record::from_rdata(
        domain,
        15,
        RData::A(A("192.0.2.17".parse().unwrap())),
    ));

    assert!(decode(response, &question).is_none());
}

/// A resolver without upstreams, so lookups never leave the test.
fn system_only() -> DohResolver {
    DohResolver::new(DohConfig {
        upstreams: Vec::new(),
        system_suffixes: Vec::new(),
    })
    .unwrap()
}

fn answer(ttl: u32) -> Answer {
    Answer {
        addresses: vec!["192.0.2.17:0".parse().unwrap()],
        ttl,
    }
}

#[tokio::test(flavor = "current_thread")]
async fn concurrent_lookups_for_one_host_share_a_single_query() {
    let resolver = system_only();
    let queries = std::sync::atomic::AtomicUsize::new(0);
    let lookup = || async {
        queries.fetch_add(1, Ordering::SeqCst);
        tokio::task::yield_now().await;
        Some(answer(15))
    };

    let answers =
        futures::future::join_all((0..8).map(|_| resolver.0.shared_lookup("cdn.example", lookup)))
            .await;

    assert_eq!(queries.load(Ordering::SeqCst), 1);
    assert!(
        answers
            .iter()
            .all(|answer| answer.as_ref().unwrap().ttl == 15)
    );
    assert!(resolver.0.lookups.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn short_ttls_stay_cached_for_the_minimum_duration() {
    let resolver = system_only();

    resolver
        .0
        .shared_lookup("cdn.example", || async { Some(answer(1)) })
        .await;

    let later = Instant::now() + MIN_CACHE_TTL - Duration::from_secs(1);
    assert_eq!(
        resolver.0.cached("cdn.example", later),
        Some(answer(1).addresses)
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_failed_lookup_is_not_cached() {
    let resolver = system_only();

    assert!(
        resolver
            .0
            .shared_lookup("cdn.example", || async { None })
            .await
            .is_none()
    );

    assert_eq!(resolver.0.cached("cdn.example", Instant::now()), None);
    assert!(resolver.0.lookups.lock().unwrap().is_empty());
}

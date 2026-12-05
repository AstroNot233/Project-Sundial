use std::fs;

use axlauncher_storage::Document;
use serde_json::{Value, json};

use super::*;

const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaae";

#[tokio::test]
async fn anonymous_and_named_launchers_keep_independent_minecraft_lists() {
    let directory = TempRoot::new();
    let data = DataDir::isolated(directory.path()).unwrap();
    let keyring = CredentialMemory::default();
    let service = AccountService::for_principal(data.clone(), &keyring, OWNER.to_owned());
    let empty = service.snapshot().await.unwrap();
    let anonymous = empty.launcher();
    assert_eq!(empty.launchers().len(), 1);
    assert!(empty.launchers().next().unwrap().name().is_none());
    assert!(empty.selected().is_none());
    assert_eq!(empty.iter().len(), 0);

    service.add_offline(anonymous, "Player", None).unwrap();
    let first = service.snapshot().await.unwrap().selected_key().unwrap();
    service.create_launcher("Second").unwrap();
    let snapshot = service.snapshot().await.unwrap();
    let second = snapshot.launcher();
    assert_ne!(anonymous, second);
    assert_eq!(
        snapshot
            .launchers()
            .find(|launcher| launcher.id() == second)
            .unwrap()
            .name(),
        Some("Second")
    );
    assert_eq!(snapshot.iter().len(), 0);
    assert!(matches!(
        service.select(second, Some(first.id())),
        Err(AccountError::Missing)
    ));
    assert!(matches!(
        service.require_launcher(second, Some(first.id())),
        Err(AccountError::Missing)
    ));
    service.add_offline(second, "SecondPlayer", None).unwrap();
    let other = service.snapshot().await.unwrap().selected_key().unwrap();
    assert_ne!(first.id(), other.id());
    assert_ne!(first, other);
    assert!(service.remove(other).await.unwrap().0);
    assert!(matches!(
        service.offline_name(other),
        Err(AccountError::Missing)
    ));
    assert_eq!(service.offline_name(first).unwrap(), "Player");

    service.select(anonymous, Some(first.id())).unwrap();
    service.select_launcher(anonymous).unwrap();
    let reopened = AccountService::for_principal(data, &keyring, OWNER.to_owned());
    assert_eq!(
        reopened.snapshot().await.unwrap().selected_key(),
        Some(first)
    );
}

#[tokio::test]
async fn an_account_cannot_join_a_second_launcher() {
    let directory = TempRoot::new();
    let data = DataDir::isolated(directory.path()).unwrap();
    let keyring = CredentialMemory::default();
    let service = AccountService::for_principal(data, &keyring, OWNER.to_owned());
    let launcher = service.snapshot().await.unwrap().launcher();
    let key = service.add_offline(launcher, "Player", None).unwrap();
    let second = service.create_launcher("Second").unwrap();

    assert!(matches!(
        service.add_offline(second, "Player", None),
        Err(AccountError::Duplicate)
    ));
    assert!(matches!(
        service.select(second, Some(key.id())),
        Err(AccountError::Missing)
    ));
    let snapshot = service.snapshot().await.unwrap();
    assert_eq!(snapshot.launcher(), second);
    assert!(snapshot.iter().all(|account| account.id() != key.id()));
}

#[tokio::test]
async fn a_dangling_archive_selection_is_rejected_without_rewriting() {
    let directory = TempRoot::new();
    let data = DataDir::isolated(directory.path()).unwrap();
    let keyring = CredentialMemory::default();
    let service = AccountService::for_principal(data.clone(), &keyring, OWNER.to_owned());
    let launcher = service.snapshot().await.unwrap().launcher();
    service.add_offline(launcher, "Player", None).unwrap();
    let path = Document::Archive.path(data.layers().archive());
    let mut archive: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    archive["selected_account"] = json!("aaaaaaaaaaaaaaaaaaaaaaaaaa");
    let bytes = serde_json::to_vec(&archive).unwrap();
    fs::write(&path, &bytes).unwrap();

    assert!(matches!(
        service.snapshot().await,
        Err(AccountError::InvalidHierarchy)
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[tokio::test]
async fn separate_device_roots_keep_documents_and_keyring_keys_scoped() {
    let left_root = TempRoot::new();
    let right_root = TempRoot::new();
    let left = DataDir::isolated(left_root.path()).unwrap();
    let right = DataDir::isolated(right_root.path()).unwrap();
    let keyring = CredentialMemory::default();
    let left_service = AccountService::new(left.clone(), &keyring).unwrap();
    let right_service = AccountService::new(right.clone(), &keyring).unwrap();
    let left_launcher = left_service.snapshot().await.unwrap().launcher();
    left_service
        .remember(left_launcher, verify().await, None)
        .await
        .unwrap();

    assert_eq!(right_service.snapshot().await.unwrap().iter().len(), 0);
    let left_owner = left.layers().device_user().file_name().unwrap();
    let keys = keyring.values.lock().unwrap();
    assert_eq!(keys.len(), 1);
    assert!(
        keys.keys()
            .all(|key| key.starts_with(left_owner.to_str().unwrap()))
    );
    drop(keys);
    assert!(
        Document::Launchers
            .path(left.layers().device_user())
            .is_file()
    );
    let right_document: Value = serde_json::from_slice(
        &fs::read(Document::Launchers.path(right.layers().device_user())).unwrap(),
    )
    .unwrap();
    assert_eq!(right_document["launchers"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_dangling_launcher_selection_is_rejected_without_rewriting() {
    let directory = TempRoot::new();
    let data = DataDir::isolated(directory.path()).unwrap();
    let file = Document::Launchers.path(data.layers().device_user());
    let keyring = CredentialMemory::default();
    let service = AccountService::for_principal(data, &keyring, OWNER.to_owned());
    let launcher = service.snapshot().await.unwrap().launcher();
    let valid: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let mut dangling = valid.clone();
    dangling["selected_launcher"] = json!(Uuid::new_v4());
    let mut duplicate = valid;
    let launchers = duplicate["launchers"].as_array_mut().unwrap();
    launchers.push(launchers[0].clone());

    for invalid in [dangling, duplicate] {
        let bytes = serde_json::to_vec(&invalid).unwrap();
        fs::write(&file, &bytes).unwrap();
        assert!(matches!(
            service.select_launcher(launcher),
            Err(AccountError::InvalidHierarchy)
        ));
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
}

#[tokio::test]
async fn an_orphaned_l3_identity_is_claimed_without_losing_its_account() {
    let directory = TempRoot::new();
    let data = DataDir::isolated(directory.path()).unwrap();
    let keyring = CredentialMemory::default();
    let service = AccountService::for_principal(data.clone(), &keyring, OWNER.to_owned());
    let launcher = service.snapshot().await.unwrap().launcher();
    service.add_offline(launcher, "Player", None).unwrap();
    let key = service.snapshot().await.unwrap().selected_key().unwrap();

    fs::remove_file(Document::Launchers.path(data.layers().device_user())).unwrap();
    let reopened = AccountService::for_principal(data, &keyring, OWNER.to_owned());
    let snapshot = reopened.snapshot().await.unwrap();
    assert_eq!(snapshot.selected_key().unwrap().id(), key.id());
}

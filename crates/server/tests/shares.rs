//! Routine share links end to end: a device shares a routine and syncs; the
//! server resolves the token from the synced rows, previews it without an
//! account, hands out content without loads, counts one use per account,
//! and stops at revocation, expiry and the owner's limit.
#![cfg(feature = "dev-auth")]
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

#[allow(dead_code, reason = "shared by several test binaries")]
mod common;

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::{Server, code};
use myos_api::shares::{ShareLimit, ShareMode};
use myos_api::{ErrorCode, Secret};
use myos_core::id::Id;
use myos_core::routine::{
    BlockKind, EffortTarget, Progression, RoutineBlock, RoutineContent, RoutineDay, RoutineItem,
    RoutineItemId, ShareMode as DomainMode,
};
use myos_core::session::Rir;
use myos_core::units::Mass;
use myos_server::auth::DevTokens;
use myos_store::{DatabaseKey, Store};
use myos_sync_http::HttpTransport;
use myos_sync_wire::share::{content_size, strip_loads};
use uuid::Uuid;

fn content() -> RoutineContent {
    let item = || RoutineItem {
        id: RoutineItemId::generate(),
        exercise: Id::generate(),
        sets: 4,
        reps: Some((6, 8)),
        effort: Rir::new(2).map(EffortTarget::Rir),
        rest: Some(Duration::from_secs(150)),
        load: Mass::from_kg(100.0),
        progression: Progression::LinearLoad,
        step: Mass::from_kg(2.5),
        note: None,
    };
    RoutineContent {
        days: vec![
            RoutineDay {
                id: myos_core::id::Id::generate(),
                name: "Pierna".into(),
                weekdays: myos_core::routine::Weekdays::default(),
                blocks: vec![RoutineBlock {
                    kind: BlockKind::Single,
                    rest: None,
                    items: vec![item(), item()],
                }],
            },
            RoutineDay {
                id: myos_core::id::Id::generate(),
                name: "Empuje".into(),
                weekdays: myos_core::routine::Weekdays::default(),
                blocks: vec![RoutineBlock {
                    kind: BlockKind::Single,
                    rest: None,
                    items: vec![item()],
                }],
            },
        ],
    }
}

fn link_token(token: &myos_store::ShareToken) -> Secret {
    Secret(URL_SAFE_NO_PAD.encode(token.as_bytes()))
}

#[test]
#[expect(clippy::too_many_lines, reason = "one scenario, step by step")]
fn shares_resolve_from_synced_rows_and_respect_every_limit() {
    let owner = Uuid::now_v7();
    let Some(server) = Server::start(
        DevTokens::default()
            .with("owner", owner)
            .with("friend", Uuid::now_v7())
            .with("second", Uuid::now_v7())
            .with("third", Uuid::now_v7()),
    ) else {
        return;
    };
    let mut phone = Store::open_in_memory(&DatabaseKey::generate().unwrap()).unwrap();
    phone
        .attach_account(owner, &[3; 32], myos_store::AccountOrigin::Existing)
        .unwrap();
    let mut link = HttpTransport::new(&server.base, "owner").unwrap();
    let routine = phone.create_routine("Fuerza", &content()).unwrap();
    let (share, token) = phone
        .share_routine(routine, DomainMode::Follow, false, None)
        .unwrap();
    let (loaded_share, loaded_token) = phone
        .share_routine(routine, DomainMode::Copy, true, None)
        .unwrap();
    phone.sync_once(&mut link).unwrap();

    // Anyone with the link previews it: name and size only.
    let anonymous = server.client();
    let preview = anonymous.preview_share(&link_token(&token)).unwrap();
    assert_eq!(preview.routine_name, "Fuerza");
    assert_eq!(preview.mode, ShareMode::Follow);
    assert!(!preview.includes_loads);
    assert_eq!((preview.days, preview.exercises), (2, 3));
    // Malformed and unknown tokens.
    assert_eq!(
        code(anonymous.preview_share(&Secret("short".into()))),
        ErrorCode::ShareUnavailable
    );
    assert_eq!(
        code(anonymous.preview_share(&Secret(URL_SAFE_NO_PAD.encode([0_u8; 16])))),
        ErrorCode::ShareUnavailable
    );
    // Redeeming needs an account.
    let mut guessing = server.client();
    guessing.set_access_token(&Secret("guess".into()));
    assert_eq!(
        code(guessing.redeem_share(&link_token(&token))),
        ErrorCode::Unauthorized
    );

    // Redeemed: the current version without loads.
    let friend = server.dev("friend");
    let redeemed = friend.redeem_share(&link_token(&token)).unwrap();
    assert_eq!(redeemed.share_id, share.uuid());
    assert_eq!(redeemed.mode, ShareMode::Follow);
    assert_eq!(
        strip_loads(&redeemed.content.0).unwrap(),
        redeemed.content.0
    );
    let stored = phone.routine(routine).unwrap();
    assert_eq!(redeemed.version_id, stored.version.uuid());
    let expected = phone.shared_content(share, jiff::Timestamp::now()).unwrap();
    assert!(expected.items().all(|item| item.load.is_none()));
    assert_eq!(content_size(&redeemed.content.0).unwrap().exercises, 3);
    // A share with loads keeps them.
    let with_loads = friend.redeem_share(&link_token(&loaded_token)).unwrap();
    assert!(with_loads.includes_loads);
    assert_ne!(
        strip_loads(&with_loads.content.0).unwrap(),
        with_loads.content.0
    );
    assert_eq!(with_loads.share_id, loaded_share.uuid());

    // Follow mode: a new version is handed out next time.
    let mut changed = content();
    changed.days.pop();
    let version = phone.save_routine_version(routine, &changed).unwrap();
    phone.sync_once(&mut link).unwrap();
    let again = friend.redeem_share(&link_token(&token)).unwrap();
    assert_eq!(again.version_id, version.uuid());
    assert_eq!(content_size(&again.content.0).unwrap().days, 1);

    // The owner limits it to two accounts: the friend counts once.
    let owner_api = server.dev("owner");
    owner_api
        .set_share_limit(share.uuid(), &ShareLimit { max_uses: Some(2) })
        .unwrap();
    server
        .dev("second")
        .redeem_share(&link_token(&token))
        .unwrap();
    assert_eq!(
        code(server.dev("third").redeem_share(&link_token(&token))),
        ErrorCode::ShareExhausted
    );
    friend.redeem_share(&link_token(&token)).unwrap();
    let uses = owner_api.share_uses(share.uuid()).unwrap();
    assert_eq!((uses.uses, uses.max_uses), (2, Some(2)));
    // Only the owner sees or changes the limit.
    assert_eq!(code(friend.share_uses(share.uuid())), ErrorCode::NotFound);
    assert_eq!(
        code(friend.set_share_limit(share.uuid(), &ShareLimit { max_uses: None })),
        ErrorCode::NotFound
    );

    // Revoked on the device and synced: gone for everyone.
    phone.revoke_share(share).unwrap();
    phone.sync_once(&mut link).unwrap();
    assert_eq!(
        code(anonymous.preview_share(&link_token(&token))),
        ErrorCode::ShareUnavailable
    );
    assert_eq!(
        code(friend.redeem_share(&link_token(&token))),
        ErrorCode::ShareUnavailable
    );

    // An expired link stops on its own.
    let (_, short) = phone
        .share_routine(
            routine,
            DomainMode::Copy,
            false,
            Some(jiff::Timestamp::now() + jiff::SignedDuration::from_secs(1)),
        )
        .unwrap();
    phone.sync_once(&mut link).unwrap();
    friend.redeem_share(&link_token(&short)).unwrap();
    std::thread::sleep(Duration::from_millis(1_500));
    assert_eq!(
        code(friend.redeem_share(&link_token(&short))),
        ErrorCode::ShareUnavailable
    );

    // A deleted routine takes its links with it.
    phone.delete_routine(routine).unwrap();
    phone.sync_once(&mut link).unwrap();
    assert_eq!(
        code(anonymous.preview_share(&link_token(&loaded_token))),
        ErrorCode::ShareUnavailable
    );
}

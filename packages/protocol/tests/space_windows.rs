//! The owned-window scope, the grant epoch and the frozen receipt's admission
//! predicate, exercised through the crate's public API.
//!
//! Spec: specs/authorization.md § "Space Control Plane"

use iroh::{EndpointId, SecretKey};
use kinhive_protocol::frozen::{
    FrozenReceiptBody, RECEIPT_DOMAIN_TAG, RECEIPT_VERSION, sign_receipt,
};
use kinhive_protocol::owned::{
    MAX_SCOPE_BYTES, MAX_SCOPE_COMPONENT_LEN, MAX_SCOPE_ENTRIES, MAX_SCOPE_PREFIX_LEN,
    WINDOW_VERSION,
};
use kinhive_protocol::{
    AllowAll, BoundError, DenyKey, DenyView, DeviceCertificate, FrozenReceipt, OwnedWindow,
    OwnedWindowBody, ReceiptError, ReceiptRights, Right, ScopeEntry, ScopeError, SpaceId,
    WindowError, WindowRights, WriteScope, admit_coverage, sign_window, verify_receipt,
    verify_window,
};

const NOW: u64 = 1_800_000_000;
const SKEW: u64 = 60;
const ROOT: [u8; 32] = [9u8; 32];

struct Keys {
    anchor: SecretKey,
    device: SecretKey,
    holder: SecretKey,
}

impl Keys {
    fn new() -> Self {
        Self {
            anchor: SecretKey::generate(),
            device: SecretKey::generate(),
            holder: SecretKey::generate(),
        }
    }

    fn anchor_id(&self) -> SpaceId {
        SpaceId::from_bytes(*self.anchor.public().as_bytes())
    }

    fn holder_id(&self) -> EndpointId {
        self.holder.public()
    }

    fn certificate(&self) -> DeviceCertificate {
        DeviceCertificate::issue(&self.anchor, &self.device, vec![7u8; 16])
            .expect("issue certificate")
    }
}

fn body(keys: &Keys, rights: WindowRights) -> OwnedWindowBody {
    let write_scope = rights.contains(Right::Write).then(|| {
        WriteScope::new(vec![ScopeEntry::plain(b"docs".to_vec()).expect("prefix")]).expect("scope")
    });
    OwnedWindowBody {
        version: WINDOW_VERSION,
        anchor: keys.anchor_id(),
        certificate: keys.certificate(),
        holder: keys.holder_id(),
        rights,
        write_scope,
        not_before: NOW - 300,
        expiry: NOW + 300,
        capability_id: [1u8; 16],
        line_id: [2u8; 16],
        grant_id: [3u8; 16],
        cycle: 0,
        epoch: 0,
        predecessor: None,
        extension: None,
    }
}

fn window(keys: &Keys) -> OwnedWindow {
    sign_window(body(keys, WindowRights::fetch()), &keys.device).expect("sign window")
}

fn scope_of(entries: impl Into<Vec<ScopeEntry>>) -> WriteScope {
    WriteScope::new(entries).expect("scope")
}

#[derive(Debug, Default)]
struct Deny {
    keys: Vec<DenyKey>,
    epochs: Vec<([u8; 16], u64)>,
}

impl Deny {
    fn allowing(grant_id: [u8; 16], epoch: u64) -> Self {
        Self {
            keys: Vec::new(),
            epochs: vec![(grant_id, epoch)],
        }
    }
}

impl DenyView for Deny {
    fn is_denied(&self, entry: DenyKey) -> bool {
        self.keys.contains(&entry)
    }

    fn current_epoch(&self, grant_id: [u8; 16]) -> Option<u64> {
        self.epochs
            .iter()
            .find(|(id, _)| *id == grant_id)
            .map(|(_, epoch)| *epoch)
    }
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-049]
#[test]
fn scope_over_64_entries_or_4096_bytes_is_rejected_before_allocation() {
    // A frame that declares and carries 65 entries is refused from its length
    // prefix, before a single entry is read.
    let entries: Vec<ScopeEntry> = (0..=MAX_SCOPE_ENTRIES)
        .map(|i| ScopeEntry::plain(format!("e{i}")).expect("entry"))
        .collect();
    let frame = postcard::to_stdvec(&entries).expect("encode entries");
    assert!(matches!(
        postcard::from_bytes::<WriteScope>(&frame),
        Err(postcard::Error::SerdeDeCustom)
    ));

    // A frame that declares far more entries than it carries is truncated, and
    // the decode reserves for at most MAX_SCOPE_ENTRIES either way.
    let mut frame = postcard::to_stdvec(&u64::MAX).expect("encode count");
    frame.extend_from_slice(&[0u8; 100]);
    assert!(postcard::from_bytes::<WriteScope>(&frame).is_err());

    assert_eq!(
        WriteScope::new(entries),
        Err(ScopeError::Bound(BoundError::ItemsAboveMax {
            declared: MAX_SCOPE_ENTRIES as u64 + 1,
            max: MAX_SCOPE_ENTRIES,
        }))
    );

    let entries: Vec<ScopeEntry> = (0..MAX_SCOPE_ENTRIES)
        .map(|i| ScopeEntry::plain(format!("e{i}")).expect("entry"))
        .collect();
    assert_eq!(scope_of(entries).len(), MAX_SCOPE_ENTRIES);

    // Four maximal plain entries fit the byte bound; the fifth crosses it.
    let entries: Vec<ScopeEntry> = (0..4)
        .map(|_| ScopeEntry::plain(vec![b'a'; 1000]).expect("entry"))
        .collect();
    let scope = scope_of(entries);
    assert_eq!(scope.encoded_len(), 4013);
    assert_eq!(
        postcard::to_stdvec(&scope).expect("encode scope").len(),
        scope.encoded_len(),
        "the computed size is the encoded size"
    );

    let entries: Vec<ScopeEntry> = (0..5)
        .map(|_| ScopeEntry::plain(vec![b'a'; 1000]).expect("entry"))
        .collect();
    assert_eq!(
        WriteScope::new(entries.clone()),
        Err(ScopeError::Bound(BoundError::BytesAboveMax {
            declared: 5016,
            max: MAX_SCOPE_BYTES,
        }))
    );
    let frame = postcard::to_stdvec(&entries).expect("encode entries");
    assert!(matches!(
        postcard::from_bytes::<WriteScope>(&frame),
        Err(postcard::Error::SerdeDeCustom)
    ));
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-049]
#[test]
fn plain_entry_over_1024_bytes_is_rejected() {
    let longest = format!("{}/abc", "a".repeat(MAX_SCOPE_PREFIX_LEN - 4));
    assert_eq!(longest.len(), MAX_SCOPE_PREFIX_LEN);
    assert!(
        ScopeEntry::plain(longest).is_ok(),
        "the bound itself is allowed"
    );

    let over = format!("{}/abcd", "a".repeat(MAX_SCOPE_PREFIX_LEN - 4));
    assert_eq!(
        ScopeEntry::plain(over),
        Err(ScopeError::Bound(BoundError::BytesAboveMax {
            declared: MAX_SCOPE_PREFIX_LEN as u64 + 1,
            max: MAX_SCOPE_PREFIX_LEN,
        }))
    );

    // The decoder refuses the declared length before it reserves the body.
    let mut frame = vec![0u8];
    frame.extend_from_slice(
        &postcard::to_stdvec(&(MAX_SCOPE_PREFIX_LEN as u32 + 1)).expect("encode length"),
    );
    frame.extend_from_slice(&vec![b'a'; MAX_SCOPE_PREFIX_LEN + 1]);
    assert!(matches!(
        postcard::from_bytes::<ScopeEntry>(&frame),
        Err(postcard::Error::SerdeDeCustom)
    ));
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-049]
#[test]
fn plain_prefix_matches_on_component_boundary_only() {
    let scope = scope_of(vec![ScopeEntry::plain(b"a/b".to_vec()).expect("entry")]);
    for covered in ["a/b", "a/b/c", "a/b/c.txt"] {
        assert!(scope.covers(covered), "{covered} is under a/b");
    }
    for uncovered in ["a", "a/bc", "a/bb", "", "a/b/", "a//b", "a/b/../c", "x/a/b"] {
        assert!(!scope.covers(uncovered), "{uncovered} is not under a/b");
    }
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-049]
#[test]
fn hashed_entry_covers_exactly_its_subtree() {
    let long = "a".repeat(MAX_SCOPE_COMPONENT_LEN);
    let path = format!("{long}/deep.txt");
    assert_eq!(path.len(), 1029);
    assert!(
        ScopeEntry::plain(path.clone()).is_err(),
        "a path above the plain bound needs a hashed entry"
    );

    let entry = ScopeEntry::hashed(&path).expect("hashed entry");
    assert_eq!(entry.encoded_len(), 35);
    let scope = scope_of(vec![entry]);
    for covered in [
        path.clone(),
        format!("{path}/child"),
        format!("{path}/child/deep"),
    ] {
        assert!(scope.covers(&covered), "{covered} is under the hashed path");
    }
    for uncovered in [
        "a".to_string(),
        long,
        format!("{path}x"),
        "b/deep.txt".to_string(),
    ] {
        assert!(
            !scope.covers(&uncovered),
            "{uncovered} is outside the hashed path"
        );
    }

    assert_eq!(
        ScopeEntry::hashed("a/b").expect("entry"),
        ScopeEntry::hashed("a/b").expect("entry"),
        "the chain hash is a function of the path"
    );
    assert_ne!(
        ScopeEntry::hashed("a/b").expect("entry"),
        ScopeEntry::hashed("a/c").expect("entry")
    );
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-049]
#[test]
fn depth_zero_entry_covers_the_whole_space() {
    let scope = scope_of(vec![ScopeEntry::whole_space()]);
    for covered in ["", "a", "a/b", "x/y/z.txt"] {
        assert!(scope.covers(covered), "{covered} is in the whole Space");
    }
    assert_eq!(ScopeEntry::whole_space().encoded_len(), 35);

    let deeper = scope_of(vec![ScopeEntry::hashed("a").expect("entry")]);
    assert!(!deeper.covers(""), "a deeper entry does not cover the root");
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-050]
#[test]
fn stale_epoch_is_refused() {
    let keys = Keys::new();
    let grant_id = body(&keys, WindowRights::fetch()).grant_id;

    let mut stale = body(&keys, WindowRights::fetch());
    stale.epoch = 1;
    let window = sign_window(stale, &keys.device).expect("sign window");
    assert_eq!(
        verify_window(
            &window,
            &keys.holder_id(),
            NOW,
            SKEW,
            &Deny::allowing(grant_id, 2)
        ),
        Err(WindowError::StaleEpoch {
            window: 1,
            current: 2
        })
    );

    let mut newer = body(&keys, WindowRights::fetch());
    newer.epoch = 3;
    let window = sign_window(newer, &keys.device).expect("sign window");
    assert_eq!(
        verify_window(
            &window,
            &keys.holder_id(),
            NOW,
            SKEW,
            &Deny::allowing(grant_id, 2)
        ),
        Err(WindowError::StaleEpoch {
            window: 3,
            current: 2
        }),
        "a newer epoch is not the current one either"
    );

    let mut current = body(&keys, WindowRights::fetch());
    current.epoch = 2;
    let window = sign_window(current, &keys.device).expect("sign window");
    assert!(
        verify_window(
            &window,
            &keys.holder_id(),
            NOW,
            SKEW,
            &Deny::allowing(grant_id, 2)
        )
        .is_ok()
    );
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-050]
#[test]
fn unknown_grant_is_refused() {
    let keys = Keys::new();
    let window = window(&keys);
    assert_eq!(
        verify_window(&window, &keys.holder_id(), NOW, SKEW, &Deny::default()),
        Err(WindowError::UnknownGrant)
    );
    assert_eq!(
        verify_window(
            &window,
            &keys.holder_id(),
            NOW,
            SKEW,
            &Deny::allowing([9u8; 16], 0)
        ),
        Err(WindowError::UnknownGrant),
        "another grant's epoch does not admit this window"
    );
}

fn receipt(space: &SecretKey, holder: EndpointId) -> FrozenReceipt {
    let body = FrozenReceiptBody {
        version: RECEIPT_VERSION,
        space: SpaceId::from_bytes(*space.public().as_bytes()),
        root: ROOT,
        holder,
        rights: ReceiptRights::fetch(),
        receipt_id: [4u8; 16],
        issued_at: NOW,
    };
    sign_receipt(body, space).expect("sign receipt")
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-048]
#[test]
fn admit_coverage_accepts_the_expected_space_and_root() {
    let space = SecretKey::generate();
    let receipt = receipt(&space, SecretKey::generate().public());
    let expected = SpaceId::from_bytes(*space.public().as_bytes());
    let verified = admit_coverage(&receipt, expected, &ROOT).expect("admitted");
    assert_eq!(verified.space(), expected);
    assert_eq!(verified.root(), &ROOT);
    assert!(verified.rights().contains(Right::Fetch));
    assert!(verify_receipt(&receipt, expected, &ROOT).is_ok());
    assert!(AllowAll.current_epoch([0u8; 16]).is_some());
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-048]
#[test]
fn admit_coverage_refuses_a_foreign_root() {
    let space = SecretKey::generate();
    let receipt = receipt(&space, SecretKey::generate().public());
    let expected = SpaceId::from_bytes(*space.public().as_bytes());
    assert_eq!(
        admit_coverage(&receipt, expected, &[8u8; 32]),
        Err(ReceiptError::PublicationMismatch)
    );
    assert_eq!(
        admit_coverage(
            &receipt,
            SpaceId::from_bytes(*SecretKey::generate().public().as_bytes()),
            &ROOT
        ),
        Err(ReceiptError::PublicationMismatch)
    );
    assert_ne!(RECEIPT_DOMAIN_TAG, b"kinhive/owned-window/v1");
}

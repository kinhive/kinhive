//! Reusable Space wire protocol and identity primitives for Kinhive.
//!
//! Licensed under `MIT OR Apache-2.0` (`publish = false` while pre-release).
//! See `packages/protocol/WIRE.md` for the `/kinhive/space/0` contract: the two
//! planes, the framing rules, the two control-plane artefacts and their
//! verifiers.

#![warn(clippy::print_stdout, clippy::print_stderr)]

pub mod accept;
pub mod bounded;
pub mod frozen;
pub mod head;
pub mod id;
pub mod key;
pub mod owned;
pub mod page;
pub mod request;
pub mod rights;
pub mod wire;

pub use accept::{AcceptConfig, Admitted, CarriesProof, Dispatch, Proof, SpaceAcceptLoop};
pub use bounded::{BoundError, BoundedBytes, BoundedVec};
pub use frozen::{
    FrozenReceipt, FrozenReceiptBody, ReceiptError, VerifiedReceipt, admit_coverage, sign_receipt,
    verify_receipt,
};
pub use head::{
    HEAD_VERSION, HeadAcceptance, HeadBody, HeadDenyView, HeadError, HeadTracker, SignedHead,
    TERM_CERT_VERSION, TermCertificate, VerifiedHead, decode_head, encode_head, sign_head,
    verify_head,
};
pub use id::{SpaceCapability, SpaceId, SpaceIdParseError};
pub use key::{
    CHUNK_SIZE, ContentReader, ContentSealer, KeyEnvelope, KeyError, SymKey, content_key,
    decrypt_content, deny_node_hash, encrypt_content, envelope_lookup, keyed_node_hash,
    open_epoch_key, plaintext_hash, seal_epoch_key,
};
pub use owned::{
    AllowAll, DenyKey, DenyView, DeviceCertificate, OwnedWindow, OwnedWindowBody, ScopeEntry,
    ScopeError, VerifiedWindow, WINDOW_VERSION, WindowError, WindowExtension, WriteScope,
    sign_window, verify_window,
};
pub use page::{
    CiphertextRef, EntryKind, ManifestEntry, Page, PageError, PagePlaintext, PageRef,
    SnapshotIndex, StorageSection, bucket_for_path, build_snapshot_pages, decode_page,
    decode_snapshot_index, decrypt_page, encode_page, encode_snapshot_index, encrypt_page,
    merkle_root, page_hash, snapshot_root,
};
pub use request::{
    KeyReleaseResponse, LineSet, MAX_LINE_SET, SpaceOp, SpaceRequest, decode_head_response,
    decode_key_release_response, decode_line_set, decode_window_hex, encode_head_response,
    encode_key_release_response, encode_line_set, encode_request_frame, encode_window_hex,
};
pub use rights::{ReceiptRights, Right, RightsError, WindowRights};
pub use wire::{MAX_FRAME_SIZE, Outcome, SPACE_ALPN, SpaceErrorCode, StrikeBudget, Verdict};

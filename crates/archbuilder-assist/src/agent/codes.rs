//! The error codes of the assistant's runs. Messages are in `locales/*/archbuilder-assist.ftl`.

use arc_base::{Category, ErrorCode};

/// The document changed since the proposal was made.
pub const STALE: ErrorCode = ErrorCode {
    code: "ab.assist.stale",
    category: Category::Conflict,
    message_id: "ab-assist-stale",
};
/// A change of an object that is protected or outside the scope of the request.
pub const OUT_OF_REACH: ErrorCode = ErrorCode {
    code: "ab.assist.out_of_reach",
    category: Category::InvalidInput,
    message_id: "ab-assist-out-of-reach",
};
/// A proposal touches more objects than it may.
pub const TOO_MANY_CHANGES: ErrorCode = ErrorCode {
    code: "ab.assist.too_many_changes",
    category: Category::InvalidInput,
    message_id: "ab-assist-too-many-changes",
};

/// Every code of the module, for the registry checks.
pub const ALL: &[ErrorCode] = &[STALE, OUT_OF_REACH, TOO_MANY_CHANGES];

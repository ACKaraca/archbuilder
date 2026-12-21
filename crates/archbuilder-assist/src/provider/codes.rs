//! The error codes of the model providers. Messages are in `locales/*/archbuilder-assist.ftl`.

use arc_base::{Category, ErrorCode};

/// The provider settings cannot be used; the argument names the setting.
pub const CONFIG_INVALID: ErrorCode = ErrorCode {
    code: "ab.assist.config_invalid",
    category: Category::InvalidInput,
    message_id: "ab-assist-config-invalid",
};
/// The address is not `https` and not on this machine.
pub const INSECURE_URL: ErrorCode = ErrorCode {
    code: "ab.assist.insecure_url",
    category: Category::PermissionDenied,
    message_id: "ab-assist-insecure-url",
};
/// The environment variable that should hold the key is not set or cannot be sent.
pub const KEY_MISSING: ErrorCode = ErrorCode {
    code: "ab.assist.key_missing",
    category: Category::NotFound,
    message_id: "ab-assist-key-missing",
};
/// No connection to the provider, or the connection broke.
pub const UNREACHABLE: ErrorCode = ErrorCode {
    code: "ab.assist.unreachable",
    category: Category::Io,
    message_id: "ab-assist-unreachable",
};
/// The provider did not answer in time.
pub const TIMEOUT: ErrorCode = ErrorCode {
    code: "ab.assist.timeout",
    category: Category::Io,
    message_id: "ab-assist-timeout",
};
/// The provider refused the key (401) or the access (403).
pub const KEY_REFUSED: ErrorCode = ErrorCode {
    code: "ab.assist.key_refused",
    category: Category::PermissionDenied,
    message_id: "ab-assist-key-refused",
};
/// The provider still answers "too many requests" or "overloaded" after the retries.
pub const BUSY: ErrorCode = ErrorCode {
    code: "ab.assist.provider_busy",
    category: Category::LimitExceeded,
    message_id: "ab-assist-provider-busy",
};
/// The provider answered with another error.
pub const PROVIDER_ERROR: ErrorCode = ErrorCode {
    code: "ab.assist.provider_error",
    category: Category::FailedOperation,
    message_id: "ab-assist-provider-error",
};
/// The answer is not in the format of the provider kind.
pub const REPLY_INVALID: ErrorCode = ErrorCode {
    code: "ab.assist.reply_invalid",
    category: Category::CorruptData,
    message_id: "ab-assist-reply-invalid",
};
/// The answer is larger than the limit.
pub const REPLY_TOO_LARGE: ErrorCode = ErrorCode {
    code: "ab.assist.reply_too_large",
    category: Category::LimitExceeded,
    message_id: "ab-assist-reply-too-large",
};

/// Every code of this module, for the registry check.
pub const ALL: &[ErrorCode] = &[
    CONFIG_INVALID,
    INSECURE_URL,
    KEY_MISSING,
    UNREACHABLE,
    TIMEOUT,
    KEY_REFUSED,
    BUSY,
    PROVIDER_ERROR,
    REPLY_INVALID,
    REPLY_TOO_LARGE,
];

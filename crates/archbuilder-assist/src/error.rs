//! The error codes owned by `archbuilder-assist`. Messages are in
//! `locales/en-US/archbuilder-assist.ftl`.

/// The error codes owned by `archbuilder-assist`.
pub mod codes {
    use arc_base::{Category, ErrorCode};

    /// A value of the brief is outside its range.
    pub const BRIEF_INVALID: ErrorCode = ErrorCode {
        code: "ab.assist.brief_invalid",
        category: Category::InvalidInput,
        message_id: "ab-assist-brief-invalid",
    };
    /// The brief names a rule set that does not exist.
    pub const RULES_UNKNOWN: ErrorCode = ErrorCode {
        code: "ab.assist.rules_unknown",
        category: Category::NotFound,
        message_id: "ab-assist-rules-unknown",
    };
    /// A rule set file cannot be read.
    pub const RULES_INVALID: ErrorCode = ErrorCode {
        code: "ab.assist.rules_invalid",
        category: Category::InvalidInput,
        message_id: "ab-assist-rules-invalid",
    };
    /// The rooms asked for do not fit in the storeys asked for.
    pub const PROGRAM_TOO_LARGE: ErrorCode = ErrorCode {
        code: "ab.assist.program_too_large",
        category: Category::InvalidInput,
        message_id: "ab-assist-program-too-large",
    };
    /// No layout satisfies the brief.
    pub const NO_LAYOUT: ErrorCode = ErrorCode {
        code: "ab.assist.no_layout",
        category: Category::InvalidInput,
        message_id: "ab-assist-no-layout",
    };
    /// A command of the plan was refused; nothing of the plan stays in the document.
    pub const STEP_FAILED: ErrorCode = ErrorCode {
        code: "ab.assist.step_failed",
        category: Category::Conflict,
        message_id: "ab-assist-step-failed",
    };
    /// The plan breaks a rule that must hold.
    pub const PLAN_REFUSED: ErrorCode = ErrorCode {
        code: "ab.assist.plan_refused",
        category: Category::InvalidInput,
        message_id: "ab-assist-plan-refused",
    };
    /// The building asked for is larger than its plot; the message has briefs that fit.
    pub const PLOT_EXCEEDED: ErrorCode = ErrorCode {
        code: "ab.assist.plot_exceeded",
        category: Category::InvalidInput,
        message_id: "ab-assist-plot-exceeded",
    };
    /// No building of the kind was found for the plot.
    pub const PLOT_UNFIT: ErrorCode = ErrorCode {
        code: "ab.assist.plot_unfit",
        category: Category::InvalidInput,
        message_id: "ab-assist-plot-unfit",
    };
    /// No way leads to a room.
    pub const ROOM_NOT_REACHED: ErrorCode = ErrorCode {
        code: "ab.assist.room_not_reached",
        category: Category::Conflict,
        message_id: "ab-assist-room-not-reached",
    };
    /// A room is reached only through a private one.
    pub const ROOM_THROUGH_PRIVATE: ErrorCode = ErrorCode {
        code: "ab.assist.room_through_private",
        category: Category::Conflict,
        message_id: "ab-assist-room-through-private",
    };
    /// A stair is in front of a door.
    pub const DOOR_AT_STAIR: ErrorCode = ErrorCode {
        code: "ab.assist.door_at_stair",
        category: Category::Conflict,
        message_id: "ab-assist-door-at-stair",
    };
    /// Furniture is in front of a door.
    pub const DOOR_BEHIND_FURNITURE: ErrorCode = ErrorCode {
        code: "ab.assist.door_behind_furniture",
        category: Category::Conflict,
        message_id: "ab-assist-door-behind-furniture",
    };
    /// An elevator stands in a room of another use.
    pub const ELEVATOR_IN_ROOM: ErrorCode = ErrorCode {
        code: "ab.assist.elevator_in_room",
        category: Category::Conflict,
        message_id: "ab-assist-elevator-in-room",
    };

    /// A part of a building reaches over the boundary of its plot.
    pub const BEYOND_PLOT: ErrorCode = ErrorCode {
        code: "ab.assist.beyond_plot",
        category: Category::Conflict,
        message_id: "ab-assist-beyond-plot",
    };

    /// Every code of the crate, for the registry checks.
    pub const ALL: &[ErrorCode] = &[
        BRIEF_INVALID,
        RULES_UNKNOWN,
        RULES_INVALID,
        PROGRAM_TOO_LARGE,
        NO_LAYOUT,
        STEP_FAILED,
        PLAN_REFUSED,
        PLOT_EXCEEDED,
        PLOT_UNFIT,
        ROOM_NOT_REACHED,
        ROOM_THROUGH_PRIVATE,
        DOOR_AT_STAIR,
        DOOR_BEHIND_FURNITURE,
        ELEVATOR_IN_ROOM,
        BEYOND_PLOT,
    ];
}

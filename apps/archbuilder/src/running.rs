//! What the running tool will make, as the palette and the ribbon show it, and the changes they
//! ask for. The controller publishes the values each frame and applies the changes to the options
//! of its tool; nothing here touches a document.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use arc_app::application::TabId;
use arc_base::ObjectId;
use arc_ui::PromptControls;
use archbuilder_model::element_type::TypeKind;

/// The most changes kept for one tab until its controller takes them.
const MAX_CHANGES: usize = 32;
/// The most tabs remembered.
const MAX_TABS: usize = 64;

/// The values the next element gets. A field the tool has no option for is `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct Running {
    /// The kind of element the tool makes.
    pub kind: TypeKind,
    /// The storey it stands on.
    pub storey: ObjectId,
    /// A wall's location line.
    pub location: Option<String>,
    /// The offset of the base from the storey's level, in meters.
    pub base_offset: Option<f64>,
    /// Walls held by a level.
    pub top_offset: Option<f64>,
    /// Walls; `None` follows the type.
    pub room_bounding: Option<Option<bool>>,
    /// The level the top is held by; `Some(None)` when the top is free.
    pub top_level: Option<Option<ObjectId>>,
    /// The free height in meters.
    pub height: Option<f64>,
    /// A floor's or ceiling's offset from the level, in meters.
    pub offset: Option<f64>,
    /// A roof's overhang in meters.
    pub overhang: Option<f64>,
    /// A door's or window's width in meters.
    pub width: Option<f64>,
    /// A window's sill height in meters.
    pub sill: Option<f64>,
}

impl Running {
    /// The values of a tool that has only its type and storey.
    #[must_use]
    pub fn new(kind: TypeKind, storey: ObjectId) -> Self {
        Self {
            kind,
            storey,
            location: None,
            base_offset: None,
            top_offset: None,
            room_bounding: None,
            top_level: None,
            height: None,
            offset: None,
            overhang: None,
            width: None,
            sill: None,
        }
    }
}

/// A tool that runs one command whose parameters are its values: columns, beams, stairs,
/// railings and components.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    /// The command it runs.
    pub command: &'static str,
    /// The storey the next element stands on.
    pub storey: ObjectId,
    /// The parameters chosen in the palette.
    pub chosen: serde_json::Map<String, serde_json::Value>,
}

/// One change of the options of the running tool.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// The storey the element stands on.
    Storey(ObjectId),
    /// A parameter of the command of a [`Tool`].
    Param(&'static str, serde_json::Value),
    /// A wall's location line.
    Location(&'static str),
    /// The base's offset from the storey's level.
    BaseOffset(f64),
    /// The height of the top above the level that holds it.
    TopOffset(f64),
    /// Whether the wall bounds rooms.
    RoomBounding(Option<bool>),
    /// The level that holds the top; `None` leaves it free.
    TopLevel(Option<ObjectId>),
    /// The free height.
    Height(f64),
    /// A floor's or ceiling's offset.
    Offset(f64),
    /// A roof's overhang.
    Overhang(f64),
    /// A door's or window's width.
    Width(f64),
    /// A window's sill height.
    Sill(f64),
    /// Whether walls join at their corners.
    Join(bool),
    /// A length as typed in the ribbon, which the controller reads in the project's units.
    Typed(Entry, String),
    /// Ends the tool; what was placed stays.
    Stop,
}

/// A length field of the ribbon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// The offset from the drawn shape.
    Offset,
    /// The corner radius.
    Radius,
    /// The free height.
    Height,
}

impl Entry {
    /// The word of the prompt that takes the value.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Offset => "offset",
            Self::Radius => "radius",
            Self::Height => "height",
        }
    }
}

/// A tool that draws outlines, each with its own contextual ribbon tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawing {
    /// Walls.
    Wall,
    /// Floors and the openings in them.
    Floor,
    /// Roofs.
    Roof,
    /// Ceilings.
    Ceiling,
    /// Room separation lines.
    Separation,
    /// Railings.
    Railing,
    /// Beams.
    Beam,
}

/// What the ribbon tab of a drawing tool shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    /// The tool.
    pub tool: Drawing,
    /// The shapes and options of the prompt in progress.
    pub options: PromptControls,
    /// The labels of the tab by message identifier, in the interface language.
    pub words: BTreeMap<String, String>,
    /// The offset and corner radius as texts, for tools that have them.
    pub lengths: Option<[String; 2]>,
    /// Whether the shape in use rounds corners, so the radius counts.
    pub rounds: bool,
    /// Whether walls join at their corners.
    pub join: Option<bool>,
    /// The location line, for walls.
    pub location: Option<String>,
    /// The levels the top can be held by (`None` is free), and the one in use.
    pub tops: Vec<(Option<ObjectId>, String)>,
    /// The level that holds the top.
    pub top: Option<ObjectId>,
    /// The free height as text, when the top is free.
    pub height: Option<String>,
}

#[derive(Default)]
struct Tab {
    shown: Option<Running>,
    tool: Option<Tool>,
    strip: Option<Strip>,
    changes: Vec<Change>,
}

static TABS: Mutex<BTreeMap<TabId, Tab>> = Mutex::new(BTreeMap::new());

fn with<R>(tab: TabId, f: impl FnOnce(&mut Tab) -> R) -> R {
    let mut tabs = TABS.lock().unwrap_or_else(PoisonError::into_inner);
    if tabs.len() >= MAX_TABS && !tabs.contains_key(&tab) {
        tabs.clear();
    }
    f(tabs.entry(tab).or_default())
}

/// What the tool of `tab` will make; `None` when no tool that makes something runs.
pub fn publish(tab: TabId, shown: Option<Running>) {
    with(tab, |t| {
        if shown.is_none() {
            t.changes.clear();
        }
        t.shown = shown;
    });
}

/// The published values of `tab`.
#[must_use]
pub fn read(tab: TabId) -> Option<Running> {
    with(tab, |t| t.shown.clone())
}

/// The one-command tool running in `tab`; `None` when there is none.
pub fn publish_tool(tab: TabId, tool: Option<Tool>) {
    with(tab, |t| t.tool = tool);
}

/// The published one-command tool of `tab`.
#[must_use]
pub fn tool(tab: TabId) -> Option<Tool> {
    with(tab, |t| t.tool.clone())
}

/// What the ribbon tab of `tab`'s drawing tool shows; `None` when no such tool runs.
pub fn publish_strip(tab: TabId, strip: Option<Strip>) {
    with(tab, |t| t.strip = strip);
}

/// The published ribbon tab of `tab`.
#[must_use]
pub fn strip(tab: TabId) -> Option<Strip> {
    with(tab, |t| t.strip.clone())
}

/// Asks the tool of `tab` for a change.
pub fn change(tab: TabId, change: Change) {
    with(tab, |t| {
        if t.changes.len() < MAX_CHANGES {
            t.changes.push(change);
        }
    });
}

/// The changes asked for since the last call.
#[must_use]
pub fn take(tab: TabId) -> Vec<Change> {
    with(tab, |t| std::mem::take(&mut t.changes))
}

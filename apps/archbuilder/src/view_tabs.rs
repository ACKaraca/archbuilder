//! The open views of a document tab as a strip of tabs over the viewport: 3D, plans, sections,
//! elevations and sheets. A view stays open until its tab is closed or the view is deleted. The
//! state is of the session: which views are open, which one is shown and whether sheets are shown
//! in the drawing area or in their window. The view the viewport draws is [`crate::plan_state`]'s;
//! a sheet tab lies over it.

use std::collections::BTreeMap;
use std::sync::Mutex;

use arc_app::application::TabId;
use arc_app::shell::{Action, PanelContext};
use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::egui::{self, Sense, Ui};
use arc_ui::{Intent, Localize};
use archbuilder_model::model_view::ViewKind;
use archbuilder_model::{model_view, sheet, spatial, types};

use crate::properties::kit;
use crate::shortcuts::ui;

/// What a tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// A view record (a storey for its default view); `None` is the default 3D view.
    View(Option<ObjectId>),
    /// A sheet, shown in the drawing area.
    Sheet(ObjectId),
}

const DEFAULT_3D: Item = Item::View(None);

/// The open views of one document tab.
#[derive(Debug, Clone)]
struct Strip {
    open: Vec<Item>,
    current: Item,
    sheets_in_area: bool,
    /// A sheet on its way back to the window.
    window: Option<ObjectId>,
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            current: DEFAULT_3D,
            sheets_in_area: false,
            window: None,
        }
    }
}

impl Strip {
    fn open(&mut self, item: Item) {
        if !self.open.contains(&item) {
            if self.open.len() >= MAX_OPEN {
                self.open.remove(0);
            }
            self.open.push(item);
        }
        self.current = item;
    }

    /// Removes the tabs `keep` refuses; a current one gives way to the next one that stays, else
    /// the one before. The new current tab when the current one was removed.
    fn retain(&mut self, keep: impl Fn(Item) -> bool) -> Option<Item> {
        let at = self.open.iter().position(|i| *i == self.current);
        let next = at
            .filter(|at| !self.open.get(*at).copied().is_some_and(&keep))
            .map(|at| {
                let after = self.open.iter().skip(at + 1).find(|i| keep(**i));
                after
                    .or_else(|| self.open.iter().take(at).rev().find(|i| keep(**i)))
                    .copied()
                    .unwrap_or(DEFAULT_3D)
            });
        self.open.retain(|i| keep(*i));
        if let Some(next) = next {
            self.open(next);
        }
        next
    }
}

/// The most tabs of one document and the most documents remembered.
const MAX_OPEN: usize = 64;
const MAX_DOCUMENTS: usize = 256;

static STRIPS: Mutex<BTreeMap<TabId, Strip>> = Mutex::new(BTreeMap::new());

fn with<R>(tab: TabId, run: impl FnOnce(&mut Strip) -> R) -> Option<R> {
    let mut all = STRIPS.lock().ok()?;
    if all.len() >= MAX_DOCUMENTS && !all.contains_key(&tab) {
        all.clear();
    }
    Some(run(all.entry(tab).or_default()))
}

/// Gives `item` a tab, when it has none, and makes it current.
pub fn opened(tab: TabId, item: Item) {
    with(tab, |s| s.open(item));
}

/// The open tabs of `tab` and the current one.
#[must_use]
pub fn list(tab: TabId) -> (Vec<Item>, Item) {
    with(tab, |s| (s.open.clone(), s.current)).unwrap_or((Vec::new(), DEFAULT_3D))
}

/// Shows `sheet` in the drawing area, where the next sheets then open too.
pub fn open_sheet(tab: TabId, sheet: ObjectId) {
    with(tab, |s| {
        s.sheets_in_area = true;
        s.open(Item::Sheet(sheet));
    });
}

/// Whether sheets open in the drawing area.
#[must_use]
pub fn sheets_in_area(tab: TabId) -> bool {
    with(tab, |s| s.sheets_in_area).unwrap_or(false)
}

/// Closes the tab of `sheet` and asks the sheet window for it; the tab to show instead.
pub fn to_window(tab: TabId, sheet: ObjectId) -> Option<Item> {
    with(tab, |s| {
        s.sheets_in_area = false;
        s.window = Some(sheet);
        s.retain(|i| i != Item::Sheet(sheet))
    })
    .flatten()
}

/// The sheet the window was asked for, once.
pub fn take_window(tab: TabId) -> Option<ObjectId> {
    with(tab, |s| s.window.take()).flatten()
}

/// Closes the tab of `item`; the new current tab when it was the current one.
pub fn close(tab: TabId, item: Item) -> Option<Item> {
    with(tab, |s| s.retain(|i| i != item)).flatten()
}

/// Closes every tab but `item`; `None` closes all, which leaves the default 3D view.
pub fn close_others(tab: TabId, item: Option<Item>) -> Option<Item> {
    with(tab, |s| {
        let next = item.unwrap_or(DEFAULT_3D);
        s.open = vec![next];
        let changed = s.current != next;
        s.current = next;
        changed.then_some(next)
    })
    .flatten()
}

/// Puts the tab of `item` at `at`.
fn move_to(tab: TabId, item: Item, at: usize) {
    with(tab, |s| {
        if let Some(from) = s.open.iter().position(|i| *i == item) {
            s.open.remove(from);
            s.open.insert(at.min(s.open.len()), item);
        }
    });
}

/// The tab `by` places after the current one, around the ends.
fn step(open: &[Item], current: Item, by: isize) -> Option<Item> {
    let n = isize::try_from(open.len()).ok().filter(|n| *n > 1)?;
    let at = isize::try_from(open.iter().position(|i| *i == current)?).ok()?;
    open.get(usize::try_from((at + by).rem_euclid(n)).ok()?)
        .copied()
}

/// The view record the view `id` of a tab shows; `None` when it is gone.
fn record(snapshot: &Snapshot, id: ObjectId) -> Option<ObjectId> {
    if model_view::is_model_view(snapshot, id) {
        return Some(id);
    }
    crate::plan_state::resolve(snapshot, id)
}

/// What the viewport draws: the view of `tab`, `None` while it is one that is gone.
fn drawn(tab: TabId, snapshot: &Snapshot) -> Option<Item> {
    match crate::plan_state::current(tab) {
        None => Some(DEFAULT_3D),
        Some(id) => record(snapshot, id).map(|v| Item::View(Some(v))),
    }
}

/// Brings the strip in line with the document and the view drawn: tabs of deleted views and
/// sheets close. The new current tab when the current one was deleted.
pub fn sync(tab: TabId, snapshot: &Snapshot) -> Option<Item> {
    let drawn = drawn(tab, snapshot);
    with(tab, |s| {
        // The view of a storey becomes its view record once an edit made one.
        for item in s.open.iter_mut().chain(std::iter::once(&mut s.current)) {
            if let Item::View(Some(id)) = item
                && let Some(to) = record(snapshot, *id)
            {
                *id = to;
            }
        }
        let mut seen = Vec::new();
        s.open.retain(|i| {
            let new = !seen.contains(i);
            seen.push(*i);
            new
        });
        if let (Item::View(_), Some(drawn)) = (s.current, drawn) {
            s.open(drawn);
        }
        if s.open.is_empty() {
            s.open(s.current);
        }
        s.retain(|item| match item {
            Item::View(None) => true,
            Item::View(Some(id)) => record(snapshot, id).is_some(),
            Item::Sheet(id) => sheet::sheets(snapshot).iter().any(|o| o.id == id),
        })
    })
    .flatten()
}

/// Makes `item` the current tab and asks for its view.
pub fn show_item(cx: &mut PanelContext<'_>, tab: TabId, item: Item) {
    with(tab, |s| s.open(item));
    let Item::View(view) = item else {
        return;
    };
    let same = cx
        .app
        .tab(tab)
        .ok()
        .is_some_and(|t| drawn(tab, &t.document().snapshot()) == Some(item));
    if !same {
        let view = view.map_or_else(|| "3d".to_owned(), |id| id.to_string());
        cx.actions
            .push(Action::Start(Intent::new(ui::OPEN_VIEW).with("view", view)));
    }
}

fn say(localize: &dyn Localize, id: &str) -> String {
    localize.message(id, &[]).unwrap_or_else(|| id.to_owned())
}

struct Message {
    message_id: &'static str,
}

const THREE_D: Message = Message {
    message_id: "ab-viewport-3d",
};
const CLOSE: Message = Message {
    message_id: "ab-view-tabs-close",
};
const CLOSE_VIEW: Message = Message {
    message_id: "ab-view-tabs-close-view",
};
const CLOSE_OTHERS: Message = Message {
    message_id: "ab-view-tabs-close-others",
};
const CLOSE_ALL: Message = Message {
    message_id: "ab-view-tabs-close-all",
};

/// The name and the icon of a tab.
pub fn face(snapshot: &Snapshot, localize: &dyn Localize, item: Item) -> (String, &'static str) {
    let id = match item {
        Item::View(None) => return (say(localize, THREE_D.message_id), "view-3d"),
        Item::View(Some(id)) | Item::Sheet(id) => id,
    };
    let object = spatial::get(snapshot, id);
    if matches!(item, Item::Sheet(_)) {
        let label = object
            .and_then(|o| sheet::Sheet::from_values(&o.values))
            .map_or_else(String::new, |s| s.label());
        return (label, "sheet");
    }
    let name = object
        .and_then(|o| types::text(&o.values, 0).map(str::to_owned))
        .unwrap_or_default();
    let icon = match model_view::settings(snapshot, id).map(|v| (v.is_drawing(), v.kind)) {
        None => "plan-view",
        Some((false, _)) => "view-3d",
        Some((true, ViewKind::Section)) => "view-section",
        Some((true, _)) => "view-elevation",
    };
    (name, icon)
}

/// Draws the strip and does what its tabs are asked.
pub fn strip(ui: &mut Ui, cx: &mut PanelContext<'_>, tab: TabId, snapshot: &Snapshot) {
    let (open, current) = list(tab);
    // Ctrl+Tab and Ctrl+Shift+Tab go through the open views.
    let by = ui.input_mut(|i| {
        let ctrl_shift = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
        if i.consume_key(ctrl_shift, egui::Key::Tab) {
            -1
        } else {
            isize::from(i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab))
        }
    });
    let mut chosen = step(&open, current, by).filter(|_| by != 0);
    let mut closed = None;
    let mut dragged = None;
    let mut places = Vec::new();
    let shown = ui.scope_id().with(("ab-view-tabs-shown", tab));
    let turned = ui.data(|d| d.get_temp::<Option<ObjectId>>(shown)) != Some(id_of(current));
    ui.data_mut(|d| d.insert_temp(shown, id_of(current)));
    egui::ScrollArea::horizontal()
        .id_salt("ab-view-tabs")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for item in &open {
                    let (name, icon) = face(snapshot, cx.localize, *item);
                    let t = arc_ui::theme::tokens(ui);
                    let color = t.colors.text_muted;
                    let button = match kit::icon(ui, icon, t.metrics.icon, color) {
                        Some(image) => egui::Button::image_and_text(image, &name),
                        None => egui::Button::new(&name),
                    };
                    let r = ui.add(
                        button
                            .selected(*item == current)
                            .sense(Sense::click_and_drag()),
                    );
                    places.push(r.rect);
                    if turned && *item == current {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        chosen = Some(*item);
                    }
                    if r.middle_clicked() {
                        closed = Some(*item);
                    }
                    if r.drag_stopped() {
                        dragged = Some(*item);
                    }
                    let close = format!("{} {name}", say(cx.localize, CLOSE_VIEW.message_id));
                    r.context_menu(|ui| {
                        if ui.button(say(cx.localize, CLOSE.message_id)).clicked() {
                            closed = Some(*item);
                            ui.close();
                        }
                        if ui
                            .button(say(cx.localize, CLOSE_OTHERS.message_id))
                            .clicked()
                        {
                            chosen = close_others(tab, Some(*item));
                            ui.close();
                        }
                        if ui.button(say(cx.localize, CLOSE_ALL.message_id)).clicked() {
                            chosen = close_others(tab, None);
                            ui.close();
                        }
                    });
                    if kit::tool(ui, "close", &close, true).clicked() {
                        closed = Some(*item);
                    }
                }
            });
        });
    if let Some((item, at)) = dragged.zip(ui.input(|i| i.pointer.latest_pos())) {
        move_to(
            tab,
            item,
            places.iter().filter(|r| r.center().x < at.x).count(),
        );
    }
    if let Some(item) = closed {
        chosen = close(tab, item);
    }
    if let Some(item) = chosen {
        show_item(cx, tab, item);
    }
}

fn id_of(item: Item) -> Option<ObjectId> {
    match item {
        Item::View(id) => id,
        Item::Sheet(id) => Some(id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;

    #[test]
    fn closing_picks_the_neighbor_and_the_last_one_leaves_the_3d_view() {
        let [a, b, c] = [1, 2, 3].map(|n| Item::View(Some(ObjectId::from_u128(n))));
        let mut strip = Strip::default();
        for item in [a, b, c, b] {
            strip.open(item);
        }
        assert_eq!(strip.open, [a, b, c]);
        assert_eq!(step(&strip.open, c, 1), Some(a));
        assert_eq!(strip.retain(|i| i != b), Some(c), "the next one");
        assert_eq!(strip.retain(|i| i != c), Some(a), "else the one before");
        assert_eq!(strip.retain(|i| i != b), None, "not the current one");
        assert_eq!(strip.retain(|i| i != a), Some(DEFAULT_3D));
        assert_eq!(strip.open, [DEFAULT_3D]);
    }
}

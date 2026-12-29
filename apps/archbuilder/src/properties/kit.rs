//! The pieces the panels of the application share: icons, icon buttons, header rows, list and
//! tree rows, and forms with aligned labels. Colors and sizes are the tokens of [`arc_ui::theme`].

use arc_ui::controls::{self, focus_ring, line_below, quiet_button, row_fill};
use arc_ui::egui::{
    self, Align, Align2, Color32, FontId, Image, Layout, Rect, Response, Role, Sense, TextStyle,
    Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use arc_ui::theme::tokens;
use arc_ui::{IconAtlas, Icons, fonts};

/// The icon atlas of the panels, with the pixel edge it was built at.
#[derive(Clone)]
struct Atlas(u32, Option<Icons>);

/// The icon `name`, `points` high, in `color`; `None` for an unknown name.
// shortcut: one atlas of its own per pixel size, until the shell hands its atlas to the panels.
pub fn icon(ui: &Ui, name: &str, points: f32, color: Color32) -> Option<Image<'static>> {
    let ctx = ui.ctx();
    let edge = IconAtlas::edge_for(points, ctx.pixels_per_point());
    let id = egui::Id::unique("ab-panel-icons").with(edge);
    let kept: Option<Atlas> = ctx.data(|d| d.get_temp(id));
    let Atlas(_, icons) = kept.filter(|a| a.0 == edge).unwrap_or_else(|| {
        let product = crate::chrome::icons();
        let all: Vec<(&str, &str)> = arc_ui::icons::STARTER
            .iter()
            .copied()
            .chain(product.iter().map(|(n, s)| (n.as_str(), s.as_str())))
            .collect();
        let built = IconAtlas::build(&all, edge).ok().map(|a| a.upload(ctx));
        let atlas = Atlas(edge, built);
        ctx.data_mut(|d| d.insert_temp(id, atlas.clone()));
        atlas
    });
    icons?.image(name, Vec2::splat(points), color)
}

/// An icon button without a frame at rest. `label` is its tooltip and accessible name.
pub fn tool(ui: &mut Ui, name: &str, label: &str, enabled: bool) -> Response {
    toggle(ui, name, label, enabled, false)
}

/// [`tool`] that shows whether it is on.
pub fn toggle(ui: &mut Ui, name: &str, label: &str, enabled: bool, on: bool) -> Response {
    let t = tokens(ui);
    let color = match (enabled, on) {
        (false, _) => t.colors.text_disabled,
        (true, true) => t.colors.accent,
        (true, false) => t.colors.text_muted,
    };
    icon_button(ui, name, label, enabled, on, color)
}

/// A [`tool`] that deletes, in the error color while the pointer or the keyboard is on it.
pub fn delete(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let t = tokens(ui);
    let response = tool(ui, "delete", label, enabled);
    if enabled
        && (response.hovered() || response.has_focus())
        && let Some(image) = icon(ui, "delete", t.metrics.icon, t.colors.error)
    {
        let size = Vec2::splat(t.metrics.icon);
        image.paint_at(ui, Rect::from_center_size(response.rect.center(), size));
    }
    response
}

fn icon_button(
    ui: &mut Ui,
    name: &str,
    label: &str,
    enabled: bool,
    on: bool,
    color: Color32,
) -> Response {
    let m = tokens(ui).metrics;
    let room = Vec2::splat((m.row_height - m.icon) / 2.0);
    with_padding(ui, room, |ui| {
        let size = Vec2::splat(m.row_height);
        let button = match icon(ui, name, m.icon, color) {
            Some(image) => quiet_button(image, on),
            None => quiet_button(label, on),
        };
        let response = ui.add_enabled(enabled, button.min_size(size));
        response.widget_info(|| {
            if on {
                WidgetInfo::selected(Role::Button, enabled, true, label)
            } else {
                WidgetInfo::labeled(Role::Button, enabled, label)
            }
        });
        response.on_hover_text(label).on_disabled_hover_text(label)
    })
}

/// An icon with a label, as a button without a frame at rest.
pub fn action(ui: &mut Ui, name: &str, label: &str, enabled: bool) -> Response {
    let t = tokens(ui);
    let color = if enabled {
        t.colors.text_muted
    } else {
        t.colors.text_disabled
    };
    let button = match icon(ui, name, t.metrics.icon, color) {
        Some(image) => quiet_button((image, label), false),
        None => quiet_button(label, false),
    };
    // Narrow at the sides, so the icon stands near the edge of what is around it.
    with_padding(ui, vec2(t.metrics.spacing, t.metrics.padding_y), |ui| {
        ui.add_enabled(enabled, button)
    })
}

/// Draws a button with other room around its contents. No [`Ui::scope`], which would keep the
/// button from going to the next line where a row wraps.
fn with_padding(ui: &mut Ui, room: Vec2, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    let usual = std::mem::replace(&mut ui.spacing_mut().button_padding, room);
    let response = add(ui);
    ui.spacing_mut().button_padding = usual;
    response
}

/// A field for one line of text, which stands in the middle of a field higher than the line.
pub fn edit(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).align(egui::Align2::LEFT_CENTER)
}

/// A number field that also reads a decimal comma (see [`write_numbers`]).
pub fn number<T: egui::emath::Numeric>(value: &mut T) -> egui::DragValue<'_> {
    egui::DragValue::new(value).custom_parser(|text| {
        let plain: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        plain
            .replace(',', ".")
            .replace('\u{2212}', "-")
            .parse()
            .ok()
    })
}

/// Has the number fields write the decimal separator of `language`.
pub fn write_numbers(ctx: &egui::Context, language: &str) {
    let separator = archbuilder_model::units::decimal_separator(language);
    let formatter = &ctx.global_style().number_formatter;
    if formatter.format(0.5, 1..=1).contains(separator) {
        return;
    }
    ctx.all_styles_mut(|style| {
        style.number_formatter = egui::style::NumberFormatter::new(move |value, decimals| {
            egui::emath::format_with_decimals_in_range(value, decimals)
                .replace('.', &separator.to_string())
        });
    });
}

/// A choice from a list, with the mark and the cut of the interface.
pub fn combo(salt: impl egui::AsIdSalt) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(salt)
        .icon(controls::combo_mark)
        .truncate()
}

/// The mark of an [`egui::CollapsingHeader`].
pub fn fold_mark(ui: &mut Ui, openness: f32, response: &Response) {
    let color = tokens(ui).colors.text_muted;
    let rtl = ui.layout().prefer_right_to_left();
    controls::chevron(ui.painter(), response.rect, openness > 0.5, rtl, color);
}

/// An icon with a mark that says it opens a menu; `label` is its name.
pub fn picker(ui: &mut Ui, name: &str, label: &str, add: impl FnOnce(&mut Ui)) {
    let t = tokens(ui);
    let m = &t.metrics;
    let mark = icon(ui, "chevron-down", m.icon * 0.75, t.colors.text_muted);
    let Some((image, mark)) = icon(ui, name, m.icon, t.colors.text).zip(mark) else {
        egui::Popup::menu(&ui.button(label)).show(add);
        return;
    };
    let room = vec2(m.spacing, m.padding_y);
    let button = egui::Button::new((image, mark));
    let response = with_padding(ui, room, |ui| ui.add(button));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let response = response.on_hover_text(label);
    egui::Popup::menu(&response).show(add);
}

/// A suggestion: a quiet button with a hairline around it.
pub fn chip(ui: &mut Ui, text: &str) -> Response {
    let t = tokens(ui);
    let response = ui.add(quiet_button(text, false).wrap());
    let line = controls::hairline(&t);
    let radius = t.metrics.radius_control;
    let inside = egui::StrokeKind::Inside;
    ui.painter()
        .rect_stroke(response.rect, radius, line, inside);
    response
}

/// The height of a row that holds fields and buttons: in a compact interface they are higher than
/// a row of text.
fn control_height(ui: &Ui) -> f32 {
    let m = tokens(ui).metrics;
    let text = ui.text_style_height(&TextStyle::Body);
    m.row_height.max(text + (m.padding_y + m.stroke) * 2.0)
}

/// The margin between the edge of a panel and what is not a full-width row.
pub fn padded<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let m = tokens(ui).metrics;
    egui::Frame::new()
        .inner_margin(egui::Margin::from(vec2(m.padding_x, m.padding_y)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// The header row of a panel: what `lead` draws at the start, what `end` draws from the end
/// inwards, and a hairline under it.
pub fn header(ui: &mut Ui, end: impl FnOnce(&mut Ui), lead: impl FnOnce(&mut Ui)) {
    let t = tokens(ui);
    let m = &t.metrics;
    let size = vec2(ui.available_width(), control_height(ui) + m.padding_y * 2.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ends(ui, rect.shrink2(vec2(m.padding_x, 0.0)), end, lead);
    line_below(ui.painter(), rect, &t);
}

/// `end` from the end of `rect` inwards, then `lead` in the room that is left.
fn ends(ui: &mut Ui, rect: Rect, end: impl FnOnce(&mut Ui), lead: impl FnOnce(&mut Ui)) {
    let rtl = ui.layout().prefer_right_to_left();
    let (start_layout, end_layout) = (
        Layout::left_to_right(Align::Center),
        Layout::right_to_left(Align::Center),
    );
    let (start_layout, end_layout) = if rtl {
        (end_layout, start_layout)
    } else {
        (start_layout, end_layout)
    };
    let gap = tokens(ui).metrics.spacing;
    let mut last = ui.new_child(UiBuilder::new().max_rect(rect).layout(end_layout));
    last.spacing_mut().item_spacing.x = gap * 0.5;
    end(&mut last);
    let used = last.min_rect();
    let mut rest = rect;
    if used.width() > 0.0 {
        if rtl {
            rest.min.x = (used.right() + gap).min(rect.right());
        } else {
            rest.max.x = (used.left() - gap).max(rect.left());
        }
    }
    let mut first = ui.new_child(UiBuilder::new().max_rect(rest).layout(start_layout));
    first.set_clip_rect(rest.expand(gap * 0.5).intersect(ui.clip_rect()));
    lead(&mut first);
}

/// `text` as a muted note.
pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    let color = tokens(ui).colors.text_muted;
    ui.label(egui::RichText::new(text).color(color))
}

/// A row that spans the width of a list or a tree.
#[derive(Default)]
pub struct Row<'a> {
    /// The text.
    pub label: &'a str,
    /// The icon before the text, and its color when it is not the muted one.
    pub icon: Option<&'a str>,
    /// The color of the icon; muted when `None`.
    pub tint: Option<Color32>,
    /// Muted text at the end: a count, a type or the elements concerned.
    pub note: &'a str,
    /// The level in a tree.
    pub depth: u8,
    /// Whether the children of a tree node are shown; `None` for a leaf.
    pub open: Option<bool>,
    /// A row of a tree: a leaf keeps the place of the disclosure mark free, so that it stands
    /// under its siblings.
    pub tree: bool,
    /// A row of a tree that has no such place, as none of its siblings opens.
    pub tree_item: bool,
    /// Whether it is the chosen one.
    pub selected: bool,
    /// A semibold text: a group or the open view.
    pub strong: bool,
    /// A muted text: something closed or left out.
    pub faint: bool,
}

/// Draws `row` with the buttons that `actions` adds from its end inwards.
#[allow(clippy::too_many_lines, reason = "the parts of one row, start to end")]
pub fn row(ui: &mut Ui, row: &Row<'_>, actions: impl FnOnce(&mut Ui)) -> Response {
    let t = tokens(ui);
    let (c, m) = (&t.colors, &t.metrics);
    let rtl = ui.layout().prefer_right_to_left();
    let size = vec2(ui.available_width(), m.row_height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let role = if row.tree || row.tree_item {
            Role::TreeItem
        } else {
            Role::Button
        };
        WidgetInfo::selected(role, ui.is_enabled(), row.selected, row.label)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered() || response.contains_pointer();
    row_fill(ui.painter(), rect, row.selected, hovered, &t);
    // Laid out from left to right; a right-to-left interface mirrors every part.
    let place = |r: Rect| {
        if rtl {
            let x = rect.left() + rect.right();
            Rect::from_min_max(pos2(x - r.right(), r.top()), pos2(x - r.left(), r.bottom()))
        } else {
            r
        }
    };
    let mut at = rect.left() + m.padding_x + f32::from(row.depth) * m.indent;
    let part =
        |at: f32, width: f32| Rect::from_min_size(pos2(at, rect.top()), vec2(width, rect.height()));
    if row.tree || row.open.is_some() {
        if let Some(open) = row.open {
            let mark = place(part(at, m.icon));
            controls::chevron(ui.painter(), mark, open, rtl, c.text_muted);
        }
        at += m.icon + m.spacing;
    }
    if let Some(name) = row.icon {
        let color = row.tint.unwrap_or(c.text_muted);
        if let Some(image) = icon(ui, name, m.icon, color) {
            let middle = place(part(at, m.icon)).center();
            image.paint_at(ui, Rect::from_center_size(middle, Vec2::splat(m.icon)));
        }
        at += m.icon + m.padding_x * 0.75;
    }
    let area = Rect::from_min_max(
        pos2(at.min(rect.right()), rect.top()),
        pos2(rect.right() - m.padding_x * 0.5, rect.bottom()),
    );
    let mut end = area.right();
    ends(
        ui,
        place(area),
        |ui| {
            actions(ui);
            let used = ui.min_rect();
            if used.width() > 0.0 {
                end = place(used).left() - m.spacing;
            }
        },
        |_| {},
    );
    let font = TextStyle::Body.resolve(ui.style());
    let mut free = Rect::from_min_max(area.min, pos2(end.max(at), rect.bottom()));
    let put = |ui: &Ui, text: &str, font: FontId, color: Color32, free: Rect, last: bool| {
        let text = egui::RichText::new(text).font(font).color(color);
        let wrap = Some(egui::TextWrapMode::Truncate);
        let galley =
            egui::WidgetText::from(text).into_galley(ui, wrap, free.width(), TextStyle::Body);
        let (size, cut) = (galley.size(), galley.elided);
        let align = if last {
            Align2::RIGHT_CENTER
        } else {
            Align2::LEFT_CENTER
        };
        let at = place(align.align_size_within_rect(size, free));
        ui.painter().galley(at.min, galley, color);
        (size.x, cut)
    };
    if !row.note.is_empty() {
        // The note takes what the text leaves, but a third of the row at least.
        let wide = ui
            .painter()
            .layout_no_wrap(row.label.to_owned(), font.clone(), c.text)
            .size()
            .x;
        let room = (free.width() - wide - m.padding_x).max(free.width() / 3.0);
        let note = Rect::from_min_max(pos2(free.right() - room, free.top()), free.max);
        let small = TextStyle::Small.resolve(ui.style());
        let color = c.text_muted;
        let (used, _) = put(
            ui,
            row.note,
            small,
            color,
            note.shrink2(vec2(2.0, 0.0)),
            true,
        );
        free.max.x -= used + m.padding_x;
    }
    let font = if row.strong {
        FontId::new(font.size, fonts::semibold())
    } else {
        font
    };
    let color = if !ui.is_enabled() {
        c.text_disabled
    } else if row.faint {
        c.text_muted
    } else {
        c.text
    };
    let (_, cut) = put(ui, row.label, font, color, free, false);
    focus_ring(ui.painter(), &response, rect, &t);
    if cut {
        response.on_hover_text(row.label)
    } else {
        response
    }
}

/// A group of a tree or a list that opens and closes; whether it is open is kept under `salt`.
/// Left and right close and open it from the keyboard. A `forced` group is open and stays so.
pub fn group(
    ui: &mut Ui,
    salt: &str,
    mut head: Row<'_>,
    forced: bool,
    actions: impl FnOnce(&mut Ui),
) -> (bool, Response) {
    let id = ui.make_persistent_id(("ab-group", salt));
    let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(true);
    head.open = Some(open || forced);
    let response = row(ui, &head, actions);
    if forced {
        return (true, response);
    }
    let before = open;
    if response.clicked() {
        open = !open;
    }
    turned_by_keys(ui, &response, &mut open);
    if open != before {
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    (open, response)
}

/// The width of a part of a form, in row heights, for [`spread`].
pub const FORM: f32 = 11.0;

/// A section of a panel with its title row, open at first.
pub fn section(ui: &mut Ui, salt: &str, title: &str, add: impl FnOnce(&mut Ui)) {
    fold(ui, salt, title, true, add);
}

/// A section that is `open` at first; what `add` draws is left out while it is closed.
pub fn fold(ui: &mut Ui, salt: &str, title: &str, open: bool, add: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(("ab-section", salt));
    let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(open);
    if controls::section_header(ui, title, Some(&mut open)).clicked() {
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if open {
        ui.add_space(-ui.spacing().item_spacing.y);
        padded(ui, add);
    }
    let t = tokens(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    line_below(ui.painter(), rect, &t);
}

/// One row of a form: the label in the column all rows share, what `add` draws in the rest. A
/// unit in brackets at the end of the label stands behind the field, muted. The field is given the
/// identifier of the label, for `labelled_by`.
pub fn field<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui, egui::Id) -> R) -> R {
    let t = tokens(ui);
    let m = &t.metrics;
    let (name, unit) = split_unit(label);
    let height = control_height(ui);
    ui.horizontal(|ui| {
        let wide = (ui.available_width() * 0.4).min(m.row_height * 8.0);
        let layout = if ui.layout().prefer_right_to_left() {
            Layout::right_to_left(Align::Center)
        } else {
            Layout::left_to_right(Align::Center)
        };
        let id = ui
            .allocate_ui_with_layout(vec2(wide, height), layout, |ui| {
                ui.set_min_width(wide);
                let text = egui::RichText::new(name).color(t.colors.text_muted);
                let shown = ui.add(egui::Label::new(text).truncate());
                shown.widget_info(|| WidgetInfo::labeled(Role::Label, true, label));
                shown.id
            })
            .inner;
        // Fields fill the column, but do not run across a wide panel.
        let mut rest = ui.available_width().min(m.row_height * 10.0);
        if !unit.is_empty() {
            let font = TextStyle::Body.resolve(ui.style());
            let text = ui
                .painter()
                .layout_no_wrap(unit.to_owned(), font, t.colors.text);
            rest = (rest - text.size().x - m.spacing * 2.0).min(m.row_height * 4.0);
        }
        let shown = ui
            .allocate_ui_with_layout(vec2(rest, height), layout, |ui| {
                ui.spacing_mut().text_edit_width = rest;
                ui.spacing_mut().combo_width = rest;
                add(ui, id)
            })
            .inner;
        if !unit.is_empty() {
            muted(ui, unit);
        }
        shown
    })
    .inner
}

/// `label` and the unit in brackets at its end; a longer remark in brackets stays in the label.
fn split_unit(label: &str) -> (&str, &str) {
    label
        .strip_suffix(')')
        .and_then(|l| l.rsplit_once(" ("))
        .filter(|(_, unit)| unit.chars().count() <= 11)
        .unwrap_or((label, ""))
}

/// A remark with an icon in the color of what it says.
pub fn remark(
    ui: &mut Ui,
    name: &str,
    color: Color32,
    text: impl Into<egui::WidgetText>,
) -> Response {
    let m = tokens(ui).metrics;
    ui.horizontal_top(|ui| {
        if let Some(image) = icon(ui, name, m.icon, color) {
            ui.add(image);
        }
        ui.add(egui::Label::new(text).wrap())
    })
    .inner
}

/// The button that carries out the purpose of a form. Only one that can be pressed has the accent:
/// a disabled one is an empty outline with its label in the disabled color.
pub fn primary(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    if enabled {
        return ui.add(controls::primary_button(label));
    }
    let t = tokens(ui);
    let text = fonts::title(label).color(t.colors.text_disabled);
    let button = egui::Button::new(text).sense(Sense::hover());
    let response = ui.add(button.fill(Color32::TRANSPARENT));
    let radius = t.metrics.radius_control;
    let inside = egui::StrokeKind::Inside;
    let line = egui::Stroke::new(t.metrics.stroke, t.colors.text_disabled.gamma_multiply(0.5));
    ui.painter()
        .rect_stroke(response.rect, radius, line, inside);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, false, label));
    response
}

/// A button that deletes, marked by the error color.
pub fn danger(ui: &mut Ui, label: &str) -> Response {
    let color = tokens(ui).colors.error;
    ui.add(egui::Button::new(fonts::title(label).color(color)))
}

/// Whether the pointer that clicked `row` at the level `depth` was on its disclosure mark.
pub fn on_mark(ui: &Ui, row: &Response, depth: u8) -> bool {
    let m = tokens(ui).metrics;
    let end = m.padding_x + f32::from(depth) * m.indent + m.icon + m.spacing;
    row.interact_pointer_pos().is_some_and(|p| {
        if ui.layout().prefer_right_to_left() {
            p.x > row.rect.right() - end
        } else {
            p.x < row.rect.left() + end
        }
    })
}

/// The filter field on top of a list, with the button that empties it.
pub fn filter(ui: &mut Ui, text: &mut String, hint: &str, clear: &str) {
    let filled = !text.is_empty();
    let mut emptied = false;
    header(
        ui,
        |ui| emptied = filled && tool(ui, "close", clear, true).clicked(),
        |ui| {
            search_field(ui, text, hint);
        },
    );
    if emptied {
        text.clear();
    }
}

/// A field with the search mark in it, as wide as there is room.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    let t = tokens(ui);
    let m = &t.metrics;
    let rtl = ui.layout().prefer_right_to_left();
    let mut margin = egui::Margin::from(vec2(m.padding_x, m.padding_y));
    let mark = egui::Margin::from(m.icon + m.padding_x).left;
    if rtl {
        margin.right = margin.right.saturating_add(mark);
    } else {
        margin.left = margin.left.saturating_add(mark);
    }
    let field = edit(text)
        .hint_text(hint)
        .margin(margin)
        .desired_width(f32::INFINITY);
    let response = ui.add(field);
    if let Some(image) = icon(ui, "search", m.icon, t.colors.text_muted) {
        let inset = m.padding_x + m.icon / 2.0;
        let x = if rtl {
            response.rect.right() - inset
        } else {
            response.rect.left() + inset
        };
        let middle = pos2(x, response.rect.center().y);
        image.paint_at(ui, Rect::from_center_size(middle, Vec2::splat(m.icon)));
    }
    response
}

/// What a panel without content shows: what is missing, what to do next and, with `action`, the
/// button that does it. Whether that was clicked.
pub fn empty(ui: &mut Ui, title: &str, hint: &str, action: Option<&str>) -> bool {
    let title = title.trim_end_matches('.');
    let rows = ui.available_height() / tokens(ui).metrics.row_height;
    if rows >= 5.0 {
        controls::empty_state(ui, title, hint);
    } else if rows >= 2.5 {
        // In a low panel both lines take the whole width and no room around them.
        ui.vertical_centered(|ui| {
            ui.label(fonts::title(title));
            note(ui, hint);
        });
    } else {
        padded(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(fonts::title(title));
                note(ui, hint);
            });
        });
    }
    let Some(action) = action else {
        return false;
    };
    let gap = tokens(ui).metrics.margin;
    ui.vertical_centered(|ui| {
        ui.add_space(gap);
        ui.add(controls::primary_button(action)).clicked()
    })
    .inner
}

/// The icon of an object of the type `key`.
#[must_use]
pub fn element_icon(key: &str) -> &'static str {
    use archbuilder_model::types as t;
    match key {
        t::PROJECT => "project-info",
        t::SITE => "project-location",
        t::BUILDING => "home",
        t::STOREY | t::LEVEL => "spot-elevation",
        t::WALL => "wall",
        t::DOOR => "door",
        t::WINDOW => "window",
        t::FLOOR => "floor",
        t::FLOOR_EDGE => "floor-edge",
        t::ROOF => "roof",
        t::ROOF_EXTRUSION => "roof-extrusion",
        t::ROOF_EDGE => "roof-edge",
        t::DORMER => "dormer",
        t::CEILING => "ceiling",
        t::STAIR => "stair",
        t::RAILING => "railing",
        t::RAMP => "ramp",
        t::ELEVATOR => "elevator",
        t::SHAFT => "opening-shaft",
        t::VERTICAL_OPENING => "opening-vertical",
        t::WALL_OPENING => "opening-wall",
        t::ROOM => "room",
        t::AREA | t::AREA_SCHEME => "area",
        t::SEPARATION => "separation",
        t::COLUMN => "column",
        t::BEAM => "beam",
        t::BEAM_SYSTEM => "beam-system",
        t::TRUSS => "truss",
        t::FOUNDATION => "footing",
        t::REBAR => "rebar-cage",
        t::CONNECTION => "end-plate",
        t::MASS => "mass",
        t::RUN => "duct",
        t::GRID => "grid",
        t::REFERENCE_PLANE => "reference-plane",
        t::WORK_PLANE => "work-plane",
        t::TERRAIN => "terrain",
        t::PAD => "pad",
        t::PROPERTY_LINE => "property-line",
        t::SITE_REGION => "site-region",
        t::LINK => "link",
        t::UNDERLAY => "underlay",
        t::PLAN_VIEW => "plan-view",
        t::MODEL_VIEW => "view-3d",
        t::ANNOTATION => "text-note",
        t::GROUP_INSTANCE => "group-create",
        t::FOREIGN_ELEMENT => "import-ifc",
        t::SHEET => "sheet",
        t::SCHEDULE => "schedule",
        _ => "component",
    }
}

/// An icon button that opens a menu.
pub fn menu<R>(ui: &mut Ui, name: &str, label: &str, add: impl FnOnce(&mut Ui) -> R) -> Response {
    let response = tool(ui, name, label, true);
    egui::Popup::menu(&response).show(add);
    response
}

/// A tree row that opens on its disclosure mark alone, so a click on its text keeps its own
/// meaning. Whether it is open, and the row.
pub fn branch(ui: &mut Ui, salt: &str, mut head: Row<'_>, forced: bool) -> (bool, Response) {
    let id = ui.make_persistent_id(("ab-branch", salt));
    let before = ui.data(|d| d.get_temp(id)).unwrap_or(true);
    let depth = head.depth;
    head.open = Some(before || forced);
    let response = row(ui, &head, |_| {});
    let mut open = before;
    if response.clicked() && on_mark(ui, &response, depth) {
        open = !open;
    }
    turned_by_keys(ui, &response, &mut open);
    if open != before {
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    (before || forced, response)
}

/// Right and Left open and close the row that has the keyboard.
pub fn turned_by_keys(ui: &Ui, row: &Response, open: &mut bool) {
    if row.has_focus() {
        ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                *open = true;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                *open = false;
            }
        });
    }
}

/// Draws `count` parts with `add`: beside each other while each finds the width of `rows` row
/// heights, below each other else.
pub fn spread(ui: &mut Ui, count: usize, rows: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let m = tokens(ui).metrics;
    #[expect(clippy::cast_precision_loss, reason = "a handful of parts")]
    let needed = count as f32 * m.row_height * rows;
    if count > 1 && ui.available_width() >= needed {
        ui.columns(count, |columns| {
            for (index, column) in columns.iter_mut().enumerate() {
                add(column, index);
            }
        });
    } else {
        for index in 0..count {
            add(ui, index);
        }
    }
}

/// `text` on one line, cut where the room ends.
pub fn line(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> Response {
    ui.add(egui::Label::new(text).truncate())
}

/// `text` as a muted note that wraps.
pub fn note(ui: &mut Ui, text: &str) -> Response {
    let color = tokens(ui).colors.text_muted;
    ui.add(egui::Label::new(egui::RichText::new(text).color(color)).wrap())
}

/// A row of a form with what `end` draws from its end inwards and `lead` in the rest.
pub fn line_with(ui: &mut Ui, end: impl FnOnce(&mut Ui), lead: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), control_height(ui));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ends(ui, rect, end, lead);
}

/// An icon button that opens a small form, which stays open while it is used.
pub fn popup(ui: &mut Ui, name: &str, label: &str, add: impl FnOnce(&mut Ui)) {
    let response = tool(ui, name, label, true);
    egui::Popup::from_toggle_button_response(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(add);
}

/// The decision about a changed form at the lower edge of a panel: `Some(true)` to apply it,
/// `Some(false)` to take it back. `ready` is whether it can be applied.
pub fn decision(ui: &mut Ui, salt: &str, apply: &str, revert: &str, ready: bool) -> Option<bool> {
    let m = tokens(ui).metrics;
    let mut made = None;
    egui::Panel::bottom(egui::Id::unique(salt))
        .resizable(false)
        .frame(egui::Frame::new().inner_margin(egui::Margin::from(vec2(m.padding_x, m.padding_y))))
        .show(ui, |ui| {
            line_with(
                ui,
                |ui| {
                    ui.spacing_mut().item_spacing.x = m.padding_x;
                    if primary(ui, apply, ready).clicked() {
                        made = Some(true);
                    }
                    if ui.add(quiet_button(revert, false)).clicked() {
                        made = Some(false);
                    }
                },
                |_| {},
            );
        });
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_is_split_from_its_label_and_a_remark_is_not() {
        assert_eq!(
            split_unit("Density (kg/m\u{b3})"),
            ("Density", "kg/m\u{b3}")
        );
        assert_eq!(split_unit("Name"), ("Name", ""));
        let remark = "Handrail height (mm, 0 for none)";
        assert_eq!(split_unit(remark), (remark, ""));
    }
}

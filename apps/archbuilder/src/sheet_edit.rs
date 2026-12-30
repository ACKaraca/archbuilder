//! Moving viewports and sheet items in the sheet window (AB-SHEET-011), without a window: which
//! part of a sheet lies under a point, and the command a drag ends in. The sheet window feeds it
//! millimeters from the lower left corner of the page ([`archbuilder_io::publish::Handle`]).

use archbuilder_commands::sheet as commands;
use archbuilder_io::publish::Handle;
use archbuilder_model::sheet::{Item, LEAST_SHOWN};

use arc_base::ObjectId;
use arc_ui::Intent;

/// The index in `handles` of the part under `at` (millimeters), within `tolerance` of its extent.
/// A sheet item wins over a viewport, because it lies on top of it; among parts of one kind the
/// smallest wins, so that a small item inside a large one can be picked.
#[must_use]
pub fn hit(handles: &[Handle], at: [f64; 2], tolerance: f64) -> Option<usize> {
    let inside = |h: &Handle| {
        at[0] >= h.rect[0] - tolerance
            && at[0] <= h.rect[2] + tolerance
            && at[1] >= h.rect[1] - tolerance
            && at[1] <= h.rect[3] + tolerance
    };
    let area = |h: &Handle| (h.rect[2] - h.rect[0]) * (h.rect[3] - h.rect[1]);
    handles
        .iter()
        .enumerate()
        .filter(|(_, h)| inside(h))
        .min_by(|(_, a), (_, b)| {
            a.under
                .cmp(&b.under)
                .then(a.viewport.cmp(&b.viewport))
                .then(area(a).total_cmp(&area(b)))
        })
        .map(|(i, _)| i)
}

/// A drag of one part: where it was picked up, and how far it may go.
#[derive(Debug, Clone)]
pub struct Drag {
    handle: Handle,
    grab: [f64; 2],
    page: [f64; 2],
}

impl Drag {
    /// Starts dragging `handle`, picked up at `grab` (millimeters) on a page of `page` size.
    #[must_use]
    pub fn begin(handle: &Handle, grab: [f64; 2], page: [f64; 2]) -> Self {
        Self {
            handle: handle.clone(),
            grab,
            page,
        }
    }

    /// The new authored position when the pointer is at `at`: the part follows the pointer, to a
    /// tenth of a millimeter and never off the page.
    #[must_use]
    pub fn target(&self, at: [f64; 2]) -> [f64; 2] {
        let moved = |from: f64, grab: f64, at: f64, limit: f64| {
            ((from + at - grab).clamp(0.0, limit.max(0.0)) * 10.0).round() / 10.0
        };
        [
            moved(self.handle.at[0], self.grab[0], at[0], self.page[0]),
            moved(self.handle.at[1], self.grab[1], at[1], self.page[1]),
        ]
    }

    /// The extent the part would cover with the pointer at `at`: the outline shown while dragging.
    #[must_use]
    pub fn outline(&self, at: [f64; 2]) -> [f64; 4] {
        let to = self.target(at);
        let (dx, dy) = (to[0] - self.handle.at[0], to[1] - self.handle.at[1]);
        let r = self.handle.rect;
        [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy]
    }

    /// The command that ends the drag with the pointer released at `at`; `None` when the part
    /// would not move.
    #[must_use]
    pub fn intent(&self, at: [f64; 2]) -> Option<Intent> {
        let to = self.target(at);
        if to == self.handle.at {
            return None;
        }
        if self.handle.legend {
            return Some(
                Intent::new(archbuilder_commands::color_scheme::VIEW_COLOR_ROOMS)
                    .with("view", self.handle.id.to_string())
                    .with("legend", to.to_vec()),
            );
        }
        let (command, key) = if self.handle.viewport {
            (commands::SHEET_SET_VIEW, "viewport")
        } else {
            (commands::SHEET_SET_ITEM, "item")
        };
        Some(
            Intent::new(command)
                .with(key, self.handle.id.to_string())
                .with("x", to[0])
                .with("y", to[1]),
        )
    }
}

/// A part of an imported file that resizes or cuts it when dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    /// A corner of the shown part, counterclockwise from the lower left: resizes about the
    /// opposite corner, keeping the proportion.
    Corner(usize),
    /// An edge of the shown part, left, bottom, right or top: cuts there.
    Edge(usize),
}

/// The grips of an imported file with where each is, in millimeters.
#[must_use]
pub fn grips(item: &Item) -> Vec<(Grip, [f64; 2])> {
    let Some([a, b, c, d]) = item.corners() else {
        return Vec::new();
    };
    let middle = |p: [f64; 2], q: [f64; 2]| [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1])];
    let corners = [a, b, c, d].into_iter().enumerate();
    let edges = [middle(d, a), middle(a, b), middle(b, c), middle(c, d)];
    corners
        .map(|(i, p)| (Grip::Corner(i), p))
        .chain(
            edges
                .into_iter()
                .enumerate()
                .map(|(i, p)| (Grip::Edge(i), p)),
        )
        .collect()
}

/// An imported file as it is when `grip` is dragged to `at`.
#[must_use]
pub fn dragged_file(item: &Item, grip: Grip, at: [f64; 2]) -> Item {
    let mut out = item.clone();
    let (Some(shape), Some(corners)) = (item.file, item.corners()) else {
        return out;
    };
    let round = |v: f64| (v * 10.0).round() / 10.0;
    match grip {
        Grip::Corner(i) => {
            let fixed = corners[(i + 2) % 4];
            let from = corners[i % 4];
            let span = [from[0] - fixed[0], from[1] - fixed[1]];
            let length = span[0] * span[0] + span[1] * span[1];
            if length <= 0.0 {
                return out;
            }
            let by = ((at[0] - fixed[0]) * span[0] + (at[1] - fixed[1]) * span[1]) / length;
            let width = item.width_mm();
            let size = round(width * by).clamp(5.0, 10_000.0);
            let by = size / width;
            out.size = size;
            out.x = fixed[0] + (item.x - fixed[0]) * by;
            out.y = fixed[1] + (item.y - fixed[1]) * by;
        }
        Grip::Edge(i) => {
            let [u, v] = item.share_at(at);
            let mut crop = shape.crop;
            let (side, value) = match i {
                0 => (0, u),
                1 => (1, v),
                2 => (2, 1.0 - u),
                _ => (3, 1.0 - v),
            };
            let most = (1.0 - LEAST_SHOWN - crop[(side + 2) % 4]).max(0.0);
            crop[side] = value.clamp(0.0, most);
            out.file = Some(archbuilder_model::sheet::FileShape { crop, ..shape });
        }
    }
    out
}

/// The command that ends the drag of `grip` of the imported file `id` at `at`.
#[must_use]
pub fn file_intent(id: ObjectId, item: &Item, grip: Grip, at: [f64; 2]) -> Option<Intent> {
    let to = dragged_file(item, grip, at);
    if to == *item {
        return None;
    }
    let intent = Intent::new(commands::SHEET_SET_ITEM).with("item", id.to_string());
    Some(match grip {
        Grip::Corner(_) => intent.with("size", to.size).with("x", to.x).with("y", to.y),
        Grip::Edge(_) => intent.with("crop", to.file?.crop.to_vec()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;
    use serde_json::json;

    fn handle(id: u128, viewport: bool, rect: [f64; 4], at: [f64; 2]) -> Handle {
        Handle {
            id: ObjectId::from_u128(id),
            viewport,
            legend: false,
            under: false,
            rect,
            at,
        }
    }

    fn parts() -> Vec<Handle> {
        vec![
            handle(1, true, [100.0, 100.0, 300.0, 250.0], [200.0, 175.0]),
            handle(2, false, [120.0, 110.0, 160.0, 130.0], [140.0, 120.0]),
            handle(3, false, [500.0, 50.0, 540.0, 80.0], [520.0, 65.0]),
        ]
    }

    #[test]
    fn the_item_on_top_wins_over_the_viewport_it_lies_in() {
        let h = parts();
        assert_eq!(hit(&h, [140.0, 120.0], 0.0), Some(1));
        assert_eq!(hit(&h, [250.0, 200.0], 0.0), Some(0));
        assert_eq!(hit(&h, [400.0, 400.0], 0.0), None);
        // Just outside the extent still picks it, within the tolerance.
        assert_eq!(hit(&h, [498.0, 65.0], 0.0), None);
        assert_eq!(hit(&h, [498.0, 65.0], 3.0), Some(2));
    }

    #[test]
    fn a_drag_ends_in_one_command_with_the_moved_position() {
        let h = parts();
        let drag = Drag::begin(&h[0], [150.0, 120.0], [841.0, 594.0]);
        let intent = drag.intent([180.0, 160.04]).unwrap();
        assert_eq!(intent.command, "archbuilder.sheet.set_view");
        assert_eq!(
            serde_json::Value::Object(intent.params),
            json!({"viewport": h[0].id.to_string(), "x": 230.0, "y": 215.0})
        );
        assert_eq!(drag.outline([180.0, 160.0]), [130.0, 140.0, 330.0, 290.0]);

        let legend = Handle {
            legend: true,
            ..h[2].clone()
        };
        let drag = Drag::begin(&legend, [510.0, 60.0], [841.0, 594.0]);
        let intent = drag.intent([410.0, 70.0]).unwrap();
        assert_eq!(intent.command, "archbuilder.view.color_rooms");
        assert_eq!(
            serde_json::Value::Object(intent.params),
            json!({"view": h[2].id.to_string(), "legend": [420.0, 75.0]})
        );

        let drag = Drag::begin(&h[2], [510.0, 60.0], [841.0, 594.0]);
        let intent = drag.intent([410.0, 70.0]).unwrap();
        assert_eq!(intent.command, "archbuilder.sheet.set_item");
        assert_eq!(
            serde_json::Value::Object(intent.params),
            json!({"item": h[2].id.to_string(), "x": 420.0, "y": 75.0})
        );
    }

    #[test]
    fn a_part_stays_on_the_page_and_a_drag_without_movement_is_no_command() {
        let h = parts();
        let drag = Drag::begin(&h[2], [510.0, 60.0], [841.0, 594.0]);
        assert_eq!(drag.target([5000.0, -400.0]), [841.0, 0.0]);
        assert!(drag.intent([510.0, 60.0]).is_none());
        assert!(drag.intent([510.02, 60.0]).is_none());
    }

    #[test]
    fn a_corner_resizes_about_the_opposite_one_and_an_edge_cuts() {
        let item = Item {
            kind: archbuilder_model::sheet::ItemKind::File,
            x: 100.0,
            y: 100.0,
            schedule: None,
            viewport: None,
            size: 100.0,
            order: 1,
            file: Some(archbuilder_model::sheet::FileShape {
                aspect: 0.5,
                rotation: std::f64::consts::FRAC_PI_2,
                crop: [0.0; 4],
            }),
        };
        // Turned a quarter, 50 wide and 100 high on the page.
        let [a, _, c, _] = item.corners().unwrap();
        let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0e-6;
        assert!(close(a, [125.0, 50.0]) && close(c, [75.0, 150.0]));
        let bigger = dragged_file(&item, Grip::Corner(2), [25.0, 250.0]);
        assert!((bigger.size - 200.0).abs() < 1.0e-6);
        assert!(close(bigger.corners().unwrap()[0], a));
        // The left edge of the content lies at the bottom of the page now.
        let cut = dragged_file(&item, Grip::Edge(0), [100.0, 75.0]);
        assert!((cut.file.unwrap().crop[0] - 0.25).abs() < 1.0e-9);
    }
}

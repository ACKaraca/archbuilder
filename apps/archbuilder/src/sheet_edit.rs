//! Moving viewports and sheet items in the sheet window (AB-SHEET-011), without a window: which
//! part of a sheet lies under a point, and the command a drag ends in. The sheet window feeds it
//! millimeters from the lower left corner of the page ([`archbuilder_io::publish::Handle`]).

use archbuilder_commands::sheet as commands;
use archbuilder_io::publish::Handle;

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
            a.viewport
                .cmp(&b.viewport)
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

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::ObjectId;
    use arc_base::id::Identifier;
    use serde_json::json;

    fn handle(id: u128, viewport: bool, rect: [f64; 4], at: [f64; 2]) -> Handle {
        Handle {
            id: ObjectId::from_u128(id),
            viewport,
            legend: false,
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
}

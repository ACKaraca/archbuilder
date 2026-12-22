//! The plan drawing of the building services: runs as double lines with their center line, in the
//! color of their system.

use arc_base::{Color, ObjectId};
use arc_doc::Object;
use arc_view::{ClassStyles, LineStyle, SourceObject, Symbol, VisibilityClass};

use super::{AREA_KEY, PlanSource, curve, weight};
use crate::view::Category;
use crate::{spatial, types};

/// The line styles of a service drawn in `color`.
fn service_styles(color: Color, scale: f64) -> ClassStyles {
    let line = |w: f64| LineStyle::solid(color).with_lineweight(Some(weight(w, scale)));
    ClassStyles::default()
        .with(VisibilityClass::Visible, Some(line(0.3)))
        .with(VisibilityClass::Overhead, Some(line(0.18)))
}

impl PlanSource<'_> {
    /// The services of this storey, and the runs of other storeys that pass through it.
    pub(super) fn service_ids(&self, out: &mut Vec<ObjectId>) {
        let s = self.snapshot;
        out.extend(
            spatial::children(s, types::RUN, self.storey)
                .iter()
                .map(|o| o.id),
        );
        out.extend(
            spatial::objects(s, types::RUN)
                .iter()
                .filter(|o| o.header.owner != Some(self.storey))
                .filter(|o| {
                    crate::run::derived(s, o).is_some_and(|d| {
                        let (lo, hi) = d.z();
                        lo < self.level + self.cut && hi > self.level + self.cut
                    })
                })
                .map(|o| o.id),
        );
        // The home runs of the panels of this storey.
        out.extend(
            crate::circuit::all(s)
                .into_iter()
                .filter(|c| {
                    c.panel
                        .and_then(|p| spatial::get(s, p))
                        .is_some_and(|p| p.header.owner == Some(self.storey))
                })
                .map(|c| c.id),
        );
    }

    /// A circuit: the line from its panel through its devices.
    pub(super) fn circuit_object(&self, object: &Object) -> Option<SourceObject> {
        let circuit = crate::circuit::Circuit::of(object)?;
        let totals = crate::circuit::totals(self.snapshot, &circuit);
        let points: Vec<[f64; 2]> = totals.path.iter().map(|p| [p[0], p[1]]).collect();
        let color = crate::run::domain_color(crate::run::Domain::Conduit);
        let out = SourceObject::new(
            Category::Electrical.key(),
            service_styles(color, self.scale),
        );
        Some(out.with_symbol(Symbol::new(
            curve(&points, false)?,
            VisibilityClass::Visible,
            1,
        )))
    }

    /// A run: both edges closed at the ends, the center line and a cross at every rise or fall.
    /// At coarse detail only the center line.
    pub(super) fn run_object(
        &self,
        object: &Object,
        detail: arc_view::DetailLevel,
    ) -> Option<SourceObject> {
        let d = crate::run::derived(self.snapshot, object)?;
        let mut out = SourceObject::new(
            Category::of_domain(d.run.domain).key(),
            service_styles(d.color(), self.scale),
        );
        let class = VisibilityClass::Visible;
        let center = d.run.plan_path();
        if detail != arc_view::DetailLevel::Coarse
            && let Some(c) = curve(&d.run.plan_outline(), true)
        {
            out = out.with_symbol(Symbol::new(c, class, AREA_KEY));
        }
        if let Some(c) = curve(&center, false) {
            out = out.with_symbol(Symbol::new(c, class, 1));
        }
        let half = d.run.outer().0 / 2.0;
        for (k, p) in d.run.risers().iter().enumerate().take(64) {
            let corners = crate::run::riser_outline(*p, half, false);
            if let [a, b, c, e] = corners[..] {
                let base = 10 + u32::try_from(k).unwrap_or(0) * 2;
                for (j, line) in [[a, c], [b, e]].iter().enumerate() {
                    if let Some(c) = curve(line, false) {
                        out = out.with_symbol(Symbol::new(
                            c,
                            class,
                            base + u32::try_from(j).unwrap_or(0),
                        ));
                    }
                }
            }
        }
        Some(out)
    }
}

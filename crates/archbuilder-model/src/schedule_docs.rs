//! The document lists among the schedules (AB-SCHED-007): what a sheet, a view and a revision show
//! in the columns of [`crate::schedule`].

use arc_doc::{Object, Snapshot};

use crate::connection::ConnectionKind;
use crate::model_view::{ModelView, ViewKind};
use crate::sheet::{self, Sheet};
use crate::types::{self, PLAN_VIEW};
use crate::{drawing, revision, spatial};

/// The word of a list in the language of the project.
pub(crate) fn word(snapshot: &Snapshot, english: &str, turkish: &str) -> String {
    let in_turkish = spatial::language(snapshot) == Some("tr");
    if in_turkish { turkish } else { english }.to_owned()
}

/// The scale of a view as `1:100`; nothing for a view without one.
fn scale(snapshot: &Snapshot, view: arc_base::ObjectId) -> Option<String> {
    drawing::view_scale(snapshot, view).map(|s| format!("1:{s}"))
}

/// The text of the field `key` of a sheet.
pub(crate) fn of_sheet(snapshot: &Snapshot, object: &Object, key: &str) -> Option<String> {
    let paper = Sheet::from_values(&object.values)?;
    Some(match key {
        "paper" if paper.paper.is_empty() => format!("{} × {} mm", paper.width, paper.height),
        "paper" => paper.paper,
        "scale" => {
            let mut scales: Vec<f64> = sheet::viewports(snapshot, object.id)
                .iter()
                .filter_map(|v| drawing::view_scale(snapshot, v.viewport.view))
                .collect();
            scales.sort_by(f64::total_cmp);
            scales.dedup();
            let scales: Vec<_> = scales.iter().map(|s| format!("1:{s}")).collect();
            scales.join(", ")
        }
        "revision" => revision::on_sheet(snapshot, object.id)
            .pop()
            .map(|r| r.number)?,
        "title_block" => crate::title_block::of_sheet(snapshot, object.id)?.1.name,
        _ => return None,
    })
}

/// The text of the field `key` of a view.
pub(crate) fn of_view(snapshot: &Snapshot, object: &Object, key: &str) -> Option<String> {
    let plan = spatial::type_of(snapshot, object.id).as_deref() == Some(PLAN_VIEW);
    match key {
        "kind" => {
            let (english, turkish) = if plan {
                ("Plan", "Plan")
            } else {
                match ModelView::from_values(&object.values)?.kind {
                    ViewKind::ThreeD => ("3D view", "3D görünüm"),
                    ViewKind::Section => ("Section", "Kesit"),
                    ViewKind::Elevation => ("Elevation", "Görünüş"),
                }
            };
            Some(word(snapshot, english, turkish))
        }
        "scale" => scale(snapshot, object.id),
        "sheet" => sheets_with(snapshot, |s| {
            sheet::viewports(snapshot, s)
                .iter()
                .any(|v| v.viewport.view == object.id)
        }),
        _ => None,
    }
}

/// The text of the field `key` of a revision.
pub(crate) fn of_revision(snapshot: &Snapshot, object: &Object, key: &str) -> Option<String> {
    match key {
        "issued" => {
            let issued = revision::get(snapshot, object.id)?.issued;
            Some(if issued {
                word(snapshot, "Yes", "Evet")
            } else {
                word(snapshot, "No", "Hayır")
            })
        }
        "sheet" => sheets_with(snapshot, |s| {
            revision::on_sheet(snapshot, s)
                .iter()
                .any(|r| r.id == object.id)
        }),
        _ => None,
    }
}

/// What an element is called in a parts list: its type key, English and Turkish.
const KINDS: [(&str, &str, &str); 27] = [
    (types::WALL, "Wall", "Duvar"),
    (types::DOOR, "Door", "Kapı"),
    (types::WINDOW, "Window", "Pencere"),
    (types::FLOOR, "Floor", "Döşeme"),
    (types::FLOOR_EDGE, "Floor edge", "Döşeme kenarı"),
    (types::ROOF, "Roof", "Çatı"),
    (types::ROOF_EXTRUSION, "Roof", "Çatı"),
    (types::ROOF_EDGE, "Roof edge", "Çatı kenarı"),
    (types::DORMER, "Dormer", "Çatı penceresi"),
    (types::CEILING, "Ceiling", "Tavan"),
    (types::STAIR, "Stair", "Merdiven"),
    (types::RAMP, "Ramp", "Rampa"),
    (types::RAILING, "Railing", "Korkuluk"),
    (types::COLUMN, "Column", "Kolon"),
    (types::BEAM, "Beam", "Kiriş"),
    (types::BEAM_SYSTEM, "Beam system", "Kiriş sistemi"),
    (types::TRUSS, "Truss", "Makas"),
    (types::FOUNDATION, "Foundation", "Temel"),
    (types::REBAR, "Rebar", "Donatı"),
    (types::CONNECTION, "Connection", "Birleşim"),
    (types::RUN, "Run", "Tesisat hattı"),
    (types::COMPONENT, "Component", "Bileşen"),
    (types::FAMILY_INSERT, "Component", "Bileşen"),
    (types::ROOM, "Room", "Oda"),
    (types::ELEVATOR, "Elevator", "Asansör"),
    (types::MASS, "Mass", "Kütle"),
    (
        types::FOREIGN_ELEMENT,
        "Imported element",
        "İçe aktarılan öğe",
    ),
];

/// What a steel connection of `kind` is called in a schedule.
pub(crate) fn connection(snapshot: &Snapshot, kind: ConnectionKind) -> String {
    let (english, turkish) = match kind {
        ConnectionKind::BasePlate => ("Base plate", "Taban levhası"),
        ConnectionKind::EndPlate => ("End plate", "Alın levhası"),
        ConnectionKind::FinPlate => ("Fin plate", "Gövde levhası"),
        ConnectionKind::AngleCleat => ("Angle cleats", "Köşebentli birleşim"),
        ConnectionKind::Haunch => ("Haunch", "Guseli birleşim"),
        ConnectionKind::Splice => ("Splice", "Ek levhalı birleşim"),
        ConnectionKind::Gusset => ("Gusset plate", "Bayrak levhası"),
        ConnectionKind::Stiffener => ("Stiffeners", "Berkitme levhaları"),
        ConnectionKind::CapPlate => ("Cap plate", "Başlık levhası"),
    };
    word(snapshot, english, turkish)
}

/// The text of the field `key` of any element of the model.
pub(crate) fn of_element(snapshot: &Snapshot, object: &Object, key: &str) -> Option<String> {
    let of = spatial::type_of(snapshot, object.id).filter(|_| key == "kind")?;
    let (_, english, turkish) = KINDS.iter().find(|(k, ..)| *k == of)?;
    Some(word(snapshot, english, turkish))
}

/// What a part of a run is, in the language of the document.
pub(crate) fn part_kind(snapshot: &Snapshot, part: &crate::fabrication::Part) -> String {
    use crate::fabrication::PartKind;
    use crate::run::Domain;
    let (english, turkish) = match (part.kind, part.domain) {
        (PartKind::Straight, Domain::Duct) => ("Duct", "Düz kanal"),
        (PartKind::Straight, Domain::Pipe) => ("Pipe", "Boru"),
        (PartKind::Straight, Domain::Tray) => ("Cable tray", "Kablo tavası"),
        (PartKind::Straight, Domain::Conduit) => ("Conduit", "Boru (kablo)"),
        (PartKind::Elbow { radius: 0.0, .. }, _) => ("Miter", "Gönye birleşim"),
        (PartKind::Elbow { .. }, _) => ("Elbow", "Dirsek"),
        (PartKind::Transition { .. }, _) => ("Transition", "Redüksiyon"),
        (PartKind::Tee { .. }, _) => ("Branch", "Te ayrım"),
        (PartKind::Coupling, _) => ("Coupling", "Manşon"),
    };
    word(snapshot, english, turkish)
}

/// What a hanger is, in the language of the document.
pub(crate) fn hanger_kind(snapshot: &Snapshot, kind: crate::hanger::HangerKind) -> String {
    use crate::hanger::HangerKind;
    let (english, turkish) = match kind {
        HangerKind::Single => ("Hanger", "Askı"),
        HangerKind::Shared => ("Shared hanger", "Ortak askı"),
        HangerKind::Clamp => ("Riser clamp", "Kolon kelepçesi"),
    };
    word(snapshot, english, turkish)
}

/// What a finish is laid on, in the language of the project.
pub(crate) fn surface(snapshot: &Snapshot, surface: crate::finish::Surface) -> String {
    use crate::finish::Surface;
    let (english, turkish) = match surface {
        Surface::Floor => ("Floor", "Zemin"),
        Surface::Wall => ("Wall", "Duvar"),
        Surface::Ceiling => ("Ceiling", "Tavan"),
        Surface::Base => ("Base", "Süpürgelik"),
    };
    word(snapshot, english, turkish)
}

/// The names of the selection sets `element` is in.
pub(crate) fn sets_with(snapshot: &Snapshot, element: arc_base::ObjectId) -> String {
    let names: Vec<String> = crate::selection::all(snapshot)
        .iter()
        .filter(|s| crate::selection::members(&s.values).contains(&element))
        .filter_map(|s| types::text(&s.values, 0).map(str::to_owned))
        .collect();
    names.join(", ")
}

/// The numbers of the sheets for which `is` holds.
fn sheets_with(snapshot: &Snapshot, is: impl Fn(arc_base::ObjectId) -> bool) -> Option<String> {
    let numbers: Vec<String> = sheet::sheets(snapshot)
        .iter()
        .filter(|s| is(s.id))
        .filter_map(|s| types::text(&s.values, types::sheet::NUMBER).map(str::to_owned))
        .collect();
    (!numbers.is_empty()).then(|| numbers.join(", "))
}

//! The commands and document type set of ArchBuilder, headless.
//!
//! [`types`] is the document type set: the spatial structure types of `archbuilder-model`.
//! [`registry`] is the command set ([`structure`]): `archbuilder.project.new`,
//! `archbuilder.storey.add`, `archbuilder.storey.rename`, `archbuilder.storey.delete`,
//! `archbuilder.building.add`, `archbuilder.building.rename`, `archbuilder.level.set_elevation`, `archbuilder.object.rename`,
//! `archbuilder.object.select` (selection only, no transaction) and `archbuilder.property.set`;
//! [`wall`]: `archbuilder.wall.create`, `archbuilder.wall.delete`, `archbuilder.wall.join_style`,
//! `archbuilder.wall.disallow_join`, `archbuilder.wall.allow_join` and `archbuilder.object.delete`
//! (the selected walls and inserts, else the selected storey); [`insert`]: `archbuilder.door.place`,
//! `archbuilder.window.place`, `archbuilder.insert.flip_hand`, `archbuilder.insert.flip_facing`, `archbuilder.insert.rehost` and `archbuilder.insert.rooms`; [`floor`]:
//! `archbuilder.floor.create` and `archbuilder.floor.add_hole`; [`modify`]: `archbuilder.modify.move`,
//! `copy`, `rotate` and `mirror`; [`edit`]: align, offset, trim, split, merge, arrays, pin and unpin; [`room`]: `archbuilder.room.place` and `archbuilder.room.place_all`; [`stair`]: `archbuilder.stair.create`; [`roof`]: `archbuilder.roof.create`, `set_edge`, `move_vertex`, `move_edge`, `archbuilder.wall.attach_top` and `detach_top`; [`ceiling`]: `archbuilder.ceiling.create` and `set_slope`; [`opening`]: `archbuilder.shaft.create`, `archbuilder.vertical_opening.create` and `archbuilder.dormer_opening.create` (`archbuilder.opening.place` is in [`insert`]); [`element_type`]: `archbuilder.type.set`, `duplicate`,
//! `delete`, `assign`, `match` and `upgrade`; [`curtain`]: `archbuilder.curtain.type`, `wall`, `grid_add`, `grid_remove`, `grid_move` and `panel`; [`view`]: `archbuilder.view.duplicate`, `rename`, `delete`,
//! `hide_elements`, `show_elements` and `ensure_defaults` (plan views); [`selection`]:
//! `archbuilder.set.create`, `update`, `rename`, `delete` and `select` (selection sets); [`schedule`]:
//! `archbuilder.model.schedule` (the base quantities of every element, derived); [`stats`]:
//! `archbuilder.model.statistics` (counts of the model, derived); [`parameter`]:
//! `archbuilder.variable.create`, `set`, `rename`, `delete` and `list` (document variables);
//! [`project_parameter`]: `archbuilder.parameter.create`, `update`, `rename`, `delete`, `set` and
//! `list` (project parameters and their values); [`audit`]:
//! `archbuilder.model.audit`, `archbuilder.model.audit.repair` and `archbuilder.model.performance`
//! (model health); [`annotation`]: `archbuilder.annotation.dimension`, `wall_dimension`, `text`,
//! `tag`, `tag_all`, `set`, `reattach` and `delete` (the detail layer of plan views);
//! [`sheet`]: `archbuilder.sheet.create`, `set`, `delete`, `place_view`, `set_view` and
//! `remove_view`, `place_item`, `set_item` and `remove_item` (sheets, their viewports and the
//! schedules, north arrows and scale bars on them).
//! Every change reaches a document through one of them, in one
//! transaction, with the model's validation rules applied.
//!
//! No function in this crate panics.

pub mod analytical;
pub mod annotation;
pub mod arcades;
pub mod audit;
pub mod bodies;
pub mod bring;
pub mod bvbs;
pub mod cable;
pub mod casework;
pub mod ceiling;
pub mod circuit;
pub mod circulation;
pub mod classification;
pub mod clip;
pub mod color_scheme;
pub mod compare;
pub mod concrete;
pub mod connect;
pub mod connection;
pub mod contact;
pub mod coordinates;
pub mod corner;
pub mod crop;
pub mod curtain;
pub mod datum;
pub mod detail;
pub mod detail_part;
pub mod detail_set;
pub mod drainage;
pub mod earth;
pub mod edit;
pub mod egress;
pub mod electric;
pub mod element_type;
pub mod elevator;
pub mod envelope;
pub mod error;
pub mod escape_lighting;
pub mod export_file;
pub mod face;
pub mod family;
pub mod family_project;
pub mod fire_water;
pub mod floor;
pub mod floor_edge;
pub mod floor_heating;
pub mod floor_slope;
mod followers;
pub mod foreign;
pub mod foundation;
pub mod framing;
pub mod free_form;
pub mod gas;
pub mod graph;
pub mod graphics;
pub mod group;
pub mod hardware;
pub mod hearth;
pub mod height_file;
pub mod hold;
pub mod in_place;
pub mod in_place_session;
pub mod insert;
pub mod key_table;
pub mod keynote;
pub mod kitchen;
pub mod landscape;
pub mod lateral;
pub mod lettering;
pub mod lightning;
pub mod linework;
pub mod loads;
pub mod low_voltage;
pub mod macros;
pub mod maintenance;
pub mod masonry;
pub mod mass;
pub mod material;
pub mod measure;
pub mod meet;
pub mod member_shape;
pub mod model_view;
pub mod modify;
pub mod numbering;
pub mod opening;
pub mod options;
pub mod outline;
pub mod parameter;
pub mod payment;
pub mod performance;
pub mod phase;
pub mod plant_room;
pub mod planting;
pub mod points;
pub mod precast;
pub mod price_list;
pub mod programme;
pub mod project;
pub mod project_parameter;
pub mod radiators;
pub mod rebar;
pub mod rebar_check;
pub mod revision;
pub mod road_levels;
pub mod roof;
pub mod roof_extrusion;
pub mod roof_parts;
pub mod room;
pub mod room_sheet;
pub mod room_survey;
pub mod run;
mod run_accessory;
pub mod run_drawings;
pub mod scan_build;
pub mod schedule;
pub mod schedules;
pub mod seating;
pub mod selection;
pub mod set_drawings;
pub mod setout;
pub mod sheet;
pub mod shoring;
pub mod site;
pub mod site_works;
pub mod sizing;
pub mod skin;
pub mod solar;
pub mod spaces;
pub mod split_layers;
pub mod stair;
pub mod stair_frame;
pub mod stats;
pub mod structural;
pub mod structure;
pub mod sun;
pub mod switching;
pub mod targets;
pub mod thermal_bridge;
pub mod tiling;
pub mod timber;
pub mod title_block;
pub mod transfer;
pub mod travel;
pub mod typical;
pub mod vault;
pub mod vehicle;
pub mod ventilation;
pub mod view;
pub mod view_scale;
pub mod walk;
pub mod wall;
pub mod wall_band;
pub mod wall_draw;
pub mod wall_shape;
pub mod work_item;

use std::sync::Arc;

use arc_base::Result;
use arc_command::headless::Product;
use arc_command::{Clock, Registry};
use arc_doc::graph::Evaluators;
use arc_doc::package::LockOwner;
use arc_doc::{Document, TypeRegistry};

/// A length parameter as a quantity. A bare number, a JSON number or a text without a unit
/// such as `"0.35"`, is meters on every surface; a text with a unit says its own.
///
/// # Errors
/// The errors of [`arc_command::Context::quantity`] for any other text.
pub(crate) fn length(
    ctx: &arc_command::Context<'_>,
    param: &arc_command::QuantityParam,
) -> Result<arc_base::Quantity> {
    if let arc_command::QuantityParam::Text(text) = param
        && let Ok(meters) = text.trim().parse::<f64>()
        && meters.is_finite()
    {
        return Ok(arc_base::Quantity::new(meters, arc_base::Dimension::LENGTH));
    }
    ctx.quantity(param, arc_base::Dimension::LENGTH)
}

/// An angle in radians: a JSON number is radians; a text with a unit (`"90 deg"`, `"100 gon"`)
/// says its own and a bare text number is in the project's angle unit (degrees by default).
///
/// # Errors
/// The errors of [`arc_command::Context::quantity`] for any other text.
pub(crate) fn angle(
    ctx: &arc_command::Context<'_>,
    param: &arc_command::QuantityParam,
) -> Result<f64> {
    if let arc_command::QuantityParam::Text(text) = param
        && let Some(radians) = archbuilder_model::spatial::unit_settings(ctx.snapshot()).parse(
            archbuilder_model::units::UnitKind::Angle,
            text,
            '.',
        )
    {
        return Ok(radians);
    }
    Ok(ctx.quantity(param, arc_base::Dimension::ANGLE)?.value())
}

/// A quantity of `dimension`: a bare text number of an area or a volume is square or cubic
/// meters, a length is meters, an angle is read by [`angle`]; a text with a unit says its own.
///
/// # Errors
/// The errors of [`arc_command::Context::quantity`] for any other text.
pub(crate) fn quantity(
    ctx: &arc_command::Context<'_>,
    param: &arc_command::QuantityParam,
    dimension: arc_base::Dimension,
) -> Result<arc_base::Quantity> {
    use archbuilder_model::units::UnitKind;
    let kind = [
        (arc_base::Dimension::AREA, UnitKind::Area),
        (arc_base::Dimension::VOLUME, UnitKind::Volume),
    ]
    .into_iter()
    .find_map(|(d, k)| (d == dimension).then_some(k));
    if let (arc_command::QuantityParam::Text(text), Some(kind)) = (param, kind)
        && let Some(si) =
            archbuilder_model::spatial::unit_settings(ctx.snapshot()).parse(kind, text, '.')
    {
        return Ok(arc_base::Quantity::new(si, dimension));
    }
    if dimension == arc_base::Dimension::ANGLE {
        return Ok(arc_base::Quantity::new(angle(ctx, param)?, dimension));
    }
    if dimension == arc_base::Dimension::LENGTH {
        return length(ctx, param);
    }
    ctx.quantity(param, dimension)
}

/// The name the product's headless runner reports.
pub const PRODUCT_NAME: &str = "archbuilder";

/// The document type set.
///
/// # Errors
/// The registry's errors; none occur for these declarations.
pub fn types() -> Result<TypeRegistry> {
    archbuilder_model::types()
}

/// The command set.
///
/// # Errors
/// `cmd.duplicate` when a command is registered twice; it is not for this set.
#[allow(clippy::too_many_lines, reason = "one line for each module")]
pub fn registry() -> Result<Registry> {
    let mut registry = Registry::new();
    structure::register(&mut registry)?;
    tiling::register(&mut registry)?;
    floor_heating::register(&mut registry)?;
    landscape::register(&mut registry)?;
    site_works::register(&mut registry)?;
    vehicle::register(&mut registry)?;
    lightning::register(&mut registry)?;
    masonry::register(&mut registry)?;
    timber::register(&mut registry)?;
    typical::register(&mut registry)?;
    structural::register(&mut registry)?;
    bodies::register(&mut registry)?;
    corner::register(&mut registry)?;
    face::register(&mut registry)?;
    foundation::register(&mut registry)?;
    framing::register(&mut registry)?;
    rebar::register(&mut registry)?;
    connection::register(&mut registry)?;
    analytical::register(&mut registry)?;
    wall::register(&mut registry)?;
    wall_draw::register(&mut registry)?;
    group::register(&mut registry)?;
    wall_shape::register(&mut registry)?;
    wall_band::register(&mut registry)?;
    insert::register(&mut registry)?;
    floor::register(&mut registry)?;
    floor_edge::register(&mut registry)?;
    elevator::register(&mut registry)?;
    roof_parts::register(&mut registry)?;
    floor_slope::register(&mut registry)?;
    modify::register(&mut registry)?;
    edit::register(&mut registry)?;
    room::register(&mut registry)?;
    mass::register(&mut registry)?;
    free_form::register(&mut registry)?;
    in_place::register(&mut registry)?;
    in_place_session::register(&mut registry)?;
    spaces::register(&mut registry)?;
    sun::register(&mut registry)?;
    color_scheme::register(&mut registry)?;
    stair::register(&mut registry)?;
    stair_frame::register(&mut registry)?;
    run::register(&mut registry)?;
    circuit::register(&mut registry)?;
    sizing::register(&mut registry)?;
    rebar_check::register(&mut registry)?;
    loads::register(&mut registry)?;
    performance::register(&mut registry)?;
    electric::register(&mut registry)?;
    cable::register(&mut registry)?;
    bvbs::register(&mut registry)?;
    precast::register(&mut registry)?;
    kitchen::register(&mut registry)?;
    targets::register(&mut registry)?;
    programme::register(&mut registry)?;
    hardware::register(&mut registry)?;
    setout::register(&mut registry)?;
    drainage::register(&mut registry)?;
    fire_water::register(&mut registry)?;
    gas::register(&mut registry)?;
    connect::register(&mut registry)?;
    radiators::register(&mut registry)?;
    ventilation::register(&mut registry)?;
    switching::register(&mut registry)?;
    casework::register(&mut registry)?;
    arcades::register(&mut registry)?;
    plant_room::register(&mut registry)?;
    lettering::register(&mut registry)?;
    hearth::register(&mut registry)?;
    escape_lighting::register(&mut registry)?;
    seating::register(&mut registry)?;
    thermal_bridge::register(&mut registry)?;
    low_voltage::register(&mut registry)?;
    lateral::register(&mut registry)?;
    solar::register(&mut registry)?;
    envelope::register(&mut registry)?;
    key_table::register(&mut registry)?;
    detail_part::register(&mut registry)?;
    keynote::register(&mut registry)?;
    classification::register(&mut registry)?;
    contact::register(&mut registry)?;
    detail_set::register(&mut registry)?;
    hold::register(&mut registry)?;
    skin::register(&mut registry)?;
    split_layers::register(&mut registry)?;
    numbering::register(&mut registry)?;
    circulation::register(&mut registry)?;
    roof::register(&mut registry)?;
    roof_extrusion::register(&mut registry)?;
    vault::register(&mut registry)?;
    member_shape::register(&mut registry)?;
    concrete::register(&mut registry)?;
    ceiling::register(&mut registry)?;
    opening::register(&mut registry)?;
    datum::register(&mut registry)?;
    coordinates::register(&mut registry)?;
    measure::register(&mut registry)?;
    element_type::register(&mut registry)?;
    curtain::register(&mut registry)?;
    view::register(&mut registry)?;
    view_scale::register(&mut registry)?;
    graphics::register(&mut registry)?;
    linework::register(&mut registry)?;
    crop::register(&mut registry)?;
    detail::register(&mut registry)?;
    travel::register(&mut registry)?;
    egress::register(&mut registry)?;
    work_item::register(&mut registry)?;
    price_list::register(&mut registry)?;
    payment::register(&mut registry)?;
    graph::register(&mut registry)?;
    revision::register(&mut registry)?;
    phase::register(&mut registry)?;
    options::register(&mut registry)?;
    site::register(&mut registry)?;
    earth::register(&mut registry)?;
    road_levels::register(&mut registry)?;
    shoring::register(&mut registry)?;
    planting::register(&mut registry)?;
    annotation::register(&mut registry)?;
    model_view::register(&mut registry)?;
    walk::register(&mut registry)?;
    selection::register(&mut registry)?;
    set_drawings::register(&mut registry)?;
    maintenance::register(&mut registry)?;
    room_sheet::register(&mut registry)?;
    scan_build::register(&mut registry)?;
    room_survey::register(&mut registry)?;
    compare::register(&mut registry)?;
    run_drawings::register(&mut registry)?;
    sheet::register(&mut registry)?;
    title_block::register(&mut registry)?;
    schedule::register(&mut registry)?;
    schedules::register(&mut registry)?;
    stats::register(&mut registry)?;
    material::register(&mut registry)?;
    project::register(&mut registry)?;
    parameter::register(&mut registry)?;
    project_parameter::register(&mut registry)?;
    family::register(&mut registry)?;
    family_project::register(&mut registry)?;
    audit::register(&mut registry)?;
    Ok(registry)
}

/// The product of the headless runner: the type set and the command set.
///
/// # Errors
/// The errors of [`types`] and [`registry`].
pub fn product(clock: Arc<dyn Clock>, owner: LockOwner) -> Result<Product> {
    Ok(Product {
        name: PRODUCT_NAME.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        types: Arc::new(types()?),
        evaluators: Arc::new(Evaluators::new()),
        registry: registry()?,
        clock,
        owner,
        last: None,
    })
}

/// Adds the model's commit validator to `document`. The headless runner and the tests install it;
/// the application's own documents rely on the commands running the same rules.
pub fn install(document: &Document) {
    archbuilder_model::validate::install(document);
}

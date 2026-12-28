//! Node graphs: `archbuilder.graph.save` and `archbuilder.graph.delete` keep them in the
//! project, [`preview`] works out what the nodes give and [`run`] changes the model with the
//! command nodes, as one undo step that takes the place of what the last run made
//! ([`archbuilder_model::graph`]).

use std::collections::{BTreeMap, BTreeSet};

use arc_base::{Error, ObjectId, Result};
use arc_command::invoke::{Invocation, Outcome};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{Document, FieldPath, Snapshot, Value};
use archbuilder_model::graph::{self, COMMAND, Data, Given, Graph, MAX_MADE, Node, Port, Want};
use archbuilder_model::types::{self, LEVEL, NODE_GRAPH, STOREY, node_graph as at};
use archbuilder_model::{names, schedule, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::error::codes;
use crate::structure::{create, ensure_valid, expect};
use crate::wall::OBJECT_DELETE;

/// The identifier of the command that saves a node graph.
pub const GRAPH_SAVE: &str = "archbuilder.graph.save";
/// The identifier of the command that deletes a node graph.
pub const GRAPH_DELETE: &str = "archbuilder.graph.delete";
/// The most commands of one run.
pub const MAX_CALLS: usize = 5000;
/// The undo group of a run.
const GROUP: &str = "archbuilder-graph";
/// The output of a command node: what it made, else what it worked on.
pub const MADE: &str = "elements";

/// The commands that make elements and that a node can run.
pub const MAKES: [&str; 39] = [
    crate::wall::WALL_CREATE,
    "archbuilder.wall.draw",
    "archbuilder.curtain.wall",
    "archbuilder.retaining_wall.create",
    "archbuilder.door.place",
    "archbuilder.window.place",
    "archbuilder.opening.place",
    "archbuilder.floor.create",
    "archbuilder.ceiling.create",
    "archbuilder.roof.create",
    "archbuilder.skylight.create",
    "archbuilder.dome.create",
    "archbuilder.vault.create",
    "archbuilder.shaft.create",
    "archbuilder.column.create",
    "archbuilder.beam.create",
    "archbuilder.beam_system.create",
    "archbuilder.brace.create",
    "archbuilder.truss.create",
    "archbuilder.footing.create",
    "archbuilder.footing.strip",
    "archbuilder.pile.create",
    "archbuilder.stair.create",
    "archbuilder.ramp.create",
    "archbuilder.railing.create",
    "archbuilder.component.place",
    "archbuilder.component.span",
    "archbuilder.family_insert.place",
    "archbuilder.group.place",
    "archbuilder.room.place",
    "archbuilder.separation.create",
    "archbuilder.duct.create",
    "archbuilder.pipe.create",
    "archbuilder.tray.create",
    "archbuilder.conduit.create",
    "archbuilder.mass.create",
    "archbuilder.site_region.create",
    "archbuilder.grid.create",
    "archbuilder.reference_plane.create",
];

/// The commands that change or repeat elements and that a node can run.
pub const CHANGES: [&str; 18] = [
    "archbuilder.property.set",
    "archbuilder.parameter.set",
    "archbuilder.instance.set",
    "archbuilder.type.assign",
    "archbuilder.object.rename",
    "archbuilder.element.set_phase",
    "archbuilder.face.paint",
    "archbuilder.modify.move",
    "archbuilder.modify.copy",
    "archbuilder.modify.rotate",
    "archbuilder.modify.mirror",
    "archbuilder.modify.array",
    "archbuilder.modify.array_radial",
    "archbuilder.floor.add_hole",
    "archbuilder.wall.attach_top",
    "archbuilder.wall.set_lean",
    "archbuilder.wall.add_band",
    "archbuilder.system.assign",
];

/// Parameters that a node shows from the start though the command does not require them.
const SHOWN: [&str; 14] = [
    "at", "columns", "distance", "elements", "end", "height", "host", "objects", "point", "points",
    "start", "type", "wall", "walls",
];

/// Parameters of `archbuilder.graph.save`; what is not given stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveGraph {
    /// The graph to change; else a new one.
    #[serde(default)]
    pub graph: Option<IdParam>,
    /// The name; the first free `Graph <n>` for a new graph without one.
    #[serde(default)]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// The nodes and wires as text.
    #[serde(default)]
    pub text: Option<String>,
    /// The elements its last run made: the next run replaces them.
    #[serde(default)]
    #[schemars(length(max = 20000))]
    pub made: Option<Vec<IdParam>>,
}

/// The saved graph.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GraphSaved {
    /// The graph.
    pub graph: IdParam,
}

/// Parameters of `archbuilder.graph.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteGraph {
    /// The graph; the elements it made stay.
    pub graph: IdParam,
}

fn save(ctx: &mut Context<'_>, p: SaveGraph) -> Result<GraphSaved> {
    if let Some(text) = &p.text {
        Graph::parse(text)?;
    }
    let made = p.made.map(|ids| {
        ids.into_iter()
            .map(|IdParam(id)| id)
            .collect::<BTreeSet<_>>()
    });
    let of_elements = |id: &ObjectId| {
        spatial::type_of(ctx.snapshot(), *id).is_some_and(|k| types::is_element(&k))
    };
    if !made.iter().flatten().all(of_elements) {
        return Err(Error::new(codes::KIND_MISMATCH));
    }
    let id = if let Some(IdParam(id)) = p.graph {
        expect(ctx.snapshot(), id, NODE_GRAPH)?;
        let txn = ctx.txn()?;
        if let Some(name) = p.name {
            txn.modify(id, FieldPath::new("name"), Some(Value::String(name)))?;
        }
        if let Some(text) = p.text {
            txn.modify(id, FieldPath::new("text"), Some(Value::String(text)))?;
        }
        if let Some(made) = &made {
            txn.modify(id, FieldPath::new("made"), graph::made_value(made))?;
        }
        id
    } else {
        let project =
            spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::KIND_MISMATCH))?;
        let taken = graph::all(ctx.snapshot());
        let taken = |name: &str| {
            taken
                .iter()
                .any(|g| types::text(&g.values, at::NAME).is_some_and(|n| names::same(n, name)))
        };
        let name = p.name.unwrap_or_else(|| {
            (1..)
                .map(|n| format!("Graph {n}"))
                .find(|n| !taken(n))
                .unwrap_or_default()
        });
        let text = p.text.unwrap_or_else(|| Graph::new().to_text());
        let values = vec![
            Some(Value::String(name)),
            Some(Value::String(text)),
            made.as_ref().and_then(graph::made_value),
        ];
        create(ctx, NODE_GRAPH, Some(project.id), values)?
    };
    ensure_valid(ctx)?;
    Ok(GraphSaved { graph: IdParam(id) })
}

fn delete(ctx: &mut Context<'_>, p: DeleteGraph) -> Result<()> {
    expect(ctx.snapshot(), p.graph.0, NODE_GRAPH)?;
    ctx.txn()?.delete(p.graph.0)?;
    ensure_valid(ctx)
}

pub(crate) fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        GRAPH_SAVE,
        MessageId {
            message_id: "ab-cmd-graph-save-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-graph-save-description",
        }
        .message_id,
        save,
    ))?;
    registry.register(CommandSpec::new(
        GRAPH_DELETE,
        MessageId {
            message_id: "ab-cmd-graph-delete-label",
        }
        .message_id,
        MessageId {
            message_id: "ab-cmd-graph-delete-description",
        }
        .message_id,
        delete,
    ))
}

struct MessageId {
    message_id: &'static str,
}

/// How a value is written in the parameters of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    Plain,
    Whole,
    /// Degrees of the graph become radians.
    Radians,
    /// A place with a height, which is zero.
    Point3,
}

/// A parameter of a command as an input of its node.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    /// The input.
    pub port: Port,
    /// Whether the node shows it without being asked.
    pub shown: bool,
    /// The texts it takes, when they are listed.
    pub choices: Vec<String>,
    written: Written,
}

/// The shape of one parameter's schema.
struct Shape {
    want: Want,
    depth: usize,
    choices: Vec<String>,
    written: Written,
}

fn shape(schema: &Json, defs: &Json, level: usize) -> Shape {
    let plain = |want| Shape {
        want,
        depth: 0,
        choices: Vec::new(),
        written: Written::Plain,
    };
    if level > 8 {
        return plain(Want::Any);
    }
    if let Some(name) = schema.get("$ref").and_then(Json::as_str) {
        let name = name.rsplit('/').next().unwrap_or_default();
        if name == "QuantityParam" {
            return plain(Want::Number);
        }
        return defs
            .get(name)
            .map_or_else(|| plain(Want::Any), |s| shape(s, defs, level + 1));
    }
    for key in ["anyOf", "oneOf"] {
        let Some(all) = schema.get(key).and_then(Json::as_array) else {
            continue;
        };
        let is_null = |s: &&Json| s.get("type").and_then(Json::as_str) == Some("null");
        let all: Vec<&Json> = all.iter().filter(|s| !is_null(s)).collect();
        if let [one] = all.as_slice() {
            return shape(one, defs, level + 1);
        }
        let choices: Option<Vec<String>> = all
            .iter()
            .map(|s| Some(s.get("const")?.as_str()?.to_owned()))
            .collect();
        return match choices {
            Some(choices) => Shape {
                choices,
                ..plain(Want::Text)
            },
            None => plain(Want::Any),
        };
    }
    let kind = match schema.get("type") {
        Some(Json::String(t)) => t.as_str(),
        Some(Json::Array(all)) => all
            .iter()
            .filter_map(Json::as_str)
            .find(|t| *t != "null")
            .unwrap_or_default(),
        _ => "",
    };
    match kind {
        "number" => plain(Want::Number),
        "integer" => Shape {
            written: Written::Whole,
            ..plain(Want::Number)
        },
        "boolean" => plain(Want::Switch),
        "string" if schema.get("format").and_then(Json::as_str) == Some("uuid") => {
            plain(Want::Element)
        }
        "string" => Shape {
            choices: schema
                .get("enum")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            ..plain(Want::Text)
        },
        "array" => {
            let items = schema.get("items").unwrap_or(&Json::Null);
            let inner = shape(items, defs, level + 1);
            // Two or three numbers are a place.
            let least = schema.get("minItems").and_then(Json::as_u64);
            let place = items.get("type").and_then(Json::as_str) == Some("number")
                && (level > 0 || least == Some(2) || least == Some(3));
            if place {
                Shape {
                    written: if least == Some(3) {
                        Written::Point3
                    } else {
                        Written::Plain
                    },
                    ..plain(Want::Point)
                }
            } else {
                Shape {
                    depth: inner.depth + 1,
                    ..inner
                }
            }
        }
        _ => plain(Want::Any),
    }
}

/// The parameters of a command that a node can give, the required ones first.
#[must_use]
pub fn params(spec: &CommandSpec) -> Vec<Param> {
    let schema = spec.params_schema();
    let defs = schema.get("$defs").unwrap_or(&Json::Null);
    let required: BTreeSet<&str> = schema
        .get("required")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
        .collect();
    let mut out: Vec<Param> = schema
        .get("properties")
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(name, schema)| {
            let text = schema.get("description").and_then(Json::as_str);
            let text = text.unwrap_or_default();
            // Such a parameter only steers the prompts of the command line.
            if text.starts_with("A prompt aid") {
                return None;
            }
            let shape = shape(schema, defs, 0);
            let needed = required.contains(name.as_str());
            Some(Param {
                port: Port {
                    name: name.clone(),
                    want: shape.want,
                    depth: shape.depth,
                    default: Json::Null,
                    needed,
                },
                shown: needed || SHOWN.contains(&name.as_str()),
                choices: shape.choices,
                written: if text.contains("radians")
                    && !text.contains("meters")
                    && shape.want == Want::Number
                {
                    Written::Radians
                } else {
                    shape.written
                },
            })
        })
        .collect();
    out.sort_by_key(|p| (!p.port.needed, !p.shown));
    out
}

/// Whether a node can run the command.
#[must_use]
pub fn is_offered(command: &str) -> bool {
    MAKES.contains(&command) || CHANGES.contains(&command)
}

/// The inputs of a node, of a command or not.
#[must_use]
pub fn ports(registry: &Registry, node: &Node) -> Vec<Port> {
    if node.kind == COMMAND {
        let spec = registry.get(&node.what);
        spec.map_or_else(Vec::new, |s| {
            params(s).into_iter().map(|p| p.port).collect()
        })
    } else {
        graph::ports(node)
    }
}

/// The names of what a node gives.
#[must_use]
pub fn outputs(node: &Node) -> &'static [&'static str] {
    if node.kind == COMMAND {
        &[MADE]
    } else {
        graph::kind_of(&node.kind).map_or(&[], |k| k.outputs)
    }
}

/// What the nodes of a graph gave.
#[derive(Debug, Default)]
pub struct Results {
    /// By the number of the node: its outputs, or why it has none.
    pub given: BTreeMap<u32, Result<Given>>,
    /// How often each command node calls its command.
    pub calls: BTreeMap<u32, usize>,
}

impl Results {
    /// What the command nodes gave, for the next [`preview`].
    #[must_use]
    pub fn made(&self, graph: &Graph) -> BTreeMap<u32, Given> {
        self.given
            .iter()
            .filter(|(id, _)| graph.node(**id).is_some_and(|n| n.kind == COMMAND))
            .filter_map(|(id, given)| Some((*id, given.as_ref().ok()?.clone())))
            .collect()
    }
}

/// Works out what the nodes give without a change to the model. The elements `made` by the last
/// run count as not there; a command node gives what it gave in that run, `ran`.
///
/// # Errors
/// `ab.model.graph_loop` for nodes that need each other. The errors of a node are in the results.
pub fn preview(
    registry: &Registry,
    snapshot: &Snapshot,
    graph: &Graph,
    made: &BTreeSet<ObjectId>,
    ran: &BTreeMap<u32, Given>,
) -> Result<Results> {
    let mut reader = graph::Reader::new(snapshot, made);
    let mut out = Results::default();
    for node in graph.order()? {
        let ports = ports(registry, node);
        let inputs = graph::gather(graph, node, &ports, &out.given);
        let given = if node.kind == COMMAND {
            let calls = inputs.and_then(|inputs| {
                calls(registry, snapshot, (node, None), &inputs, reader.spent())
            });
            match calls {
                Ok(calls) => {
                    out.calls.insert(node.id, calls.len());
                    let given = ran.get(&node.id).cloned();
                    given.ok_or_else(|| Error::new(archbuilder_model::error::codes::GRAPH_WAITS))
                }
                Err(e) => Err(e),
            }
        } else {
            inputs.and_then(|inputs| reader.compute(node, &inputs))
        };
        out.given.insert(node.id, given);
    }
    Ok(out)
}

/// One call of a command: its parameters and the elements it works on.
struct Call {
    params: Json,
    objects: Vec<ObjectId>,
}

/// The calls of a command node for what reaches it.
fn calls(
    registry: &Registry,
    snapshot: &Snapshot,
    (node, storey): (&Node, Option<ObjectId>),
    inputs: &[Data],
    spent: &mut usize,
) -> Result<Vec<Call>> {
    let spec = registry
        .get(&node.what)
        .filter(|_| is_offered(&node.what))
        .ok_or_else(|| Error::new(archbuilder_model::error::codes::GRAPH_KIND))?;
    let params = params(spec);
    // A list of values beside a list of elements is one value for each element.
    let deeper = |p: &Param, d: &Data| d.depth() > p.port.depth;
    let split = params
        .iter()
        .zip(inputs)
        .any(|(p, d)| p.port.want != Want::Element && deeper(p, d));
    let laced: Vec<(Data, usize)> = params
        .iter()
        .zip(inputs)
        .map(|(p, data)| {
            let whole = split && p.port.want == Want::Element && p.port.depth == 1;
            (data.clone(), if whole { 0 } else { p.port.depth })
        })
        .collect();
    let mut out = Vec::new();
    graph::each(&laced, 0, spent, &mut |values| {
        if out.len() >= MAX_CALLS {
            return Err(Error::new(archbuilder_model::error::codes::GRAPH_TOO_MANY)
                .with_arg("max", i64::try_from(MAX_CALLS).unwrap_or(i64::MAX)));
        }
        let mut map = Map::new();
        let mut objects = Vec::new();
        for (p, data) in params.iter().zip(values) {
            if *data == Data::Nothing {
                continue;
            }
            let mut value = written(snapshot, p, data).ok_or_else(|| {
                Error::new(archbuilder_model::error::codes::GRAPH_INPUT)
                    .with_arg("name", p.port.name.clone())
            })?;
            if p.port.depth == 1 && !value.is_array() {
                value = Json::Array(vec![value]);
            }
            if p.port.want == Want::Element {
                let ids = data.flat();
                objects.extend(ids.iter().filter_map(|d| match d {
                    Data::Element(id) => Some(*id),
                    _ => None,
                }));
            }
            map.insert(p.port.name.clone(), value);
        }
        // Without a storey what is made stands on the one that is open, as when it is drawn.
        let takes_storey = params.iter().any(|p| p.port.name == "storey");
        if let Some(id) = storey.filter(|_| takes_storey && !map.contains_key("storey")) {
            map.insert("storey".to_owned(), id.to_string().into());
        }
        out.push(Call {
            params: Json::Object(map),
            objects,
        });
        Ok(Vec::new())
    })?;
    Ok(out)
}

/// A value as the parameter takes it; `None` for one it does not take.
fn written(snapshot: &Snapshot, param: &Param, data: &Data) -> Option<Json> {
    if let Data::List(items) = data {
        return items
            .iter()
            .map(|d| written(snapshot, param, d))
            .collect::<Option<Vec<_>>>()
            .map(Json::Array);
    }
    match param.port.want {
        Want::Number => {
            // A text may carry a unit; the command reads it.
            let Some(v) = graph::number(data) else {
                return match data {
                    Data::Text(t) if param.written != Written::Whole => Some(t.clone().into()),
                    _ => None,
                };
            };
            Some(match param.written {
                Written::Radians => v.to_radians().into(),
                Written::Whole => whole(v)?.into(),
                _ => v.into(),
            })
        }
        Want::Switch => graph::switch(data).map(Json::Bool),
        Want::Point => match (data, param.written) {
            (Data::Point([x, y]), Written::Point3) => Some(serde_json::json!([x, y, 0.0])),
            (Data::Point([x, y]), _) => Some(serde_json::json!([x, y])),
            _ => None,
        },
        Want::Element => match data {
            Data::Element(id) => Some(id.to_string().into()),
            Data::Text(name) => {
                named(snapshot, &param.port.name, name).map(|i| i.to_string().into())
            }
            _ => None,
        },
        Want::Text => match data {
            Data::Text(t) => Some(t.clone().into()),
            Data::Number(v) => Some(schedule::plain(*v).into()),
            Data::Element(id) => Some(id.to_string().into()),
            _ => None,
        },
        Want::Any => Some(match data {
            Data::Text(t) => t.clone().into(),
            Data::Number(v) => whole(*v)
                .filter(|w| f64::from(*w).total_cmp(v).is_eq())
                .map_or_else(|| (*v).into(), Json::from),
            Data::Switch(b) => (*b).into(),
            Data::Point([x, y]) => serde_json::json!([x, y]),
            Data::Element(id) => id.to_string().into(),
            Data::Nothing | Data::List(_) => return None,
        }),
    }
}

fn whole(v: f64) -> Option<i32> {
    let v = v.round();
    #[allow(clippy::cast_possible_truncation, reason = "the range is checked")]
    (v.abs() <= f64::from(i32::MAX)).then_some(v as i32)
}

/// The object that a text names: an identifier, or the name of a storey, a level, a type or
/// whatever else has one.
fn named(snapshot: &Snapshot, param: &str, text: &str) -> Option<ObjectId> {
    if let Ok(id) = text.trim().parse::<ObjectId>() {
        return spatial::get(snapshot, id).map(|o| o.id);
    }
    let first = if param.contains("level") {
        [LEVEL, STOREY]
    } else {
        [STOREY, LEVEL]
    };
    first.into_iter().chain(types::KEYS).find_map(|key| {
        spatial::objects(snapshot, key)
            .into_iter()
            .find(|o| types::text(&o.values, 0).is_some_and(|n| names::same(n, text.trim())))
            .map(|o| o.id)
    })
}

/// Runs the command nodes of the graph `id` with the nodes `graph` as one undo step, after the
/// elements of its last run are deleted, and keeps both the graph and what it made. `storey` is
/// where elements go that no input gives a storey.
///
/// # Errors
/// The error of the first node that cannot run, with its number as the detail `node` and nothing
/// changed.
pub fn run(
    document: &Document,
    registry: &Registry,
    (id, graph): (ObjectId, &Graph),
    storey: Option<ObjectId>,
    invoke: &mut dyn FnMut(Invocation) -> Result<Outcome>,
) -> Result<Results> {
    document.begin_group(GROUP).wait()?;
    let mut invoke = |mut invocation: Invocation| {
        invocation.group = Some(GROUP.to_owned());
        invoke(invocation)
    };
    let done = nodes(document, registry, (id, graph), storey, &mut invoke);
    if done.is_ok() {
        document.end_group().wait()?;
    } else {
        document.fail_group().wait()?;
    }
    done
}

fn nodes(
    document: &Document,
    registry: &Registry,
    (id, graph): (ObjectId, &Graph),
    storey: Option<ObjectId>,
    invoke: &mut dyn FnMut(Invocation) -> Result<Outcome>,
) -> Result<Results> {
    let start = document.snapshot();
    let old = expect(&start, id, NODE_GRAPH)?;
    let old: Vec<ObjectId> = graph::made(&old)
        .into_iter()
        .filter(|id| spatial::get(&start, *id).is_some())
        .collect();
    if !old.is_empty() {
        let mut clear = Invocation::new(OBJECT_DELETE.to_owned(), Json::Object(Map::new()));
        clear.selection = old;
        invoke(clear)?;
    }
    let snapshot = document.snapshot();
    let none = BTreeSet::new();
    let mut reader = graph::Reader::new(&snapshot, &none);
    let mut out = Results::default();
    let mut made: BTreeSet<ObjectId> = BTreeSet::new();
    for node in graph.order()? {
        let at_node = |e: Error| e.with_detail("node", i64::from(node.id));
        let ports = ports(registry, node);
        let inputs = graph::gather(graph, node, &ports, &out.given).map_err(at_node)?;
        let given = if node.kind == COMMAND {
            let now = document.snapshot();
            let calls =
                calls(registry, &now, (node, storey), &inputs, reader.spent()).map_err(at_node)?;
            out.calls.insert(node.id, calls.len());
            let mut each = Vec::with_capacity(calls.len());
            for call in calls {
                let outcome =
                    invoke(Invocation::new(node.what.clone(), call.params)).map_err(at_node)?;
                let new = outcome
                    .txn_id
                    .and_then(|id| {
                        document.with_journal(|j| Some(crate::macros::made(j.get(id)?.record())))
                    })
                    .unwrap_or_default();
                let new: Vec<ObjectId> = new
                    .into_iter()
                    .filter(|m| types::is_element(&m.kind))
                    .map(|m| m.id)
                    .collect();
                made.extend(&new);
                let given = if new.is_empty() { call.objects } else { new };
                each.push(match given.as_slice() {
                    [one] => Data::Element(*one),
                    all => Data::list(all.iter().copied().map(Data::Element).collect()),
                });
            }
            Given::from([(MADE.to_owned(), Data::list(each))])
        } else if after_command(graph, node.id) {
            let now = document.snapshot();
            let mut reader = graph::Reader::new(&now, &none);
            reader.compute(node, &inputs).map_err(at_node)?
        } else {
            reader.compute(node, &inputs).map_err(at_node)?
        };
        out.given.insert(node.id, Ok(given));
    }
    let end = document.snapshot();
    made.retain(|id| spatial::get(&end, *id).is_some());
    if made.len() > MAX_MADE {
        return Err(Error::new(archbuilder_model::error::codes::GRAPH_TOO_MANY)
            .with_arg("max", i64::try_from(MAX_MADE).unwrap_or(i64::MAX)));
    }
    let ids: Vec<Json> = made.iter().map(|id| id.to_string().into()).collect();
    invoke(Invocation::new(
        GRAPH_SAVE.to_owned(),
        serde_json::json!({"graph": id.to_string(), "text": graph.to_text(), "made": ids}),
    ))?;
    Ok(out)
}

/// Whether what a node gives depends on a command.
fn after_command(graph: &Graph, id: u32) -> bool {
    let (mut seen, mut left) = (BTreeSet::new(), vec![id]);
    while let Some(id) = left.pop() {
        for w in graph.wires.iter().filter(|w| w.to == id) {
            if graph.node(w.from).is_some_and(|n| n.kind == COMMAND) {
                return true;
            }
            if seen.insert(w.from) {
                left.push(w.from);
            }
        }
    }
    false
}

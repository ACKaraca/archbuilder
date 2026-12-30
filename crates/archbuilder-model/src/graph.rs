//! Node graphs: a design as boxes with inputs and outputs, joined by wires. A node gives numbers,
//! points, texts, truth values, elements or lists of them; a command node changes the model with
//! what reaches it (`archbuilder-commands` runs those). The record keeps the graph as text and the
//! elements its last run made, which the next run replaces.
//!
//! An input that wants one value and gets a list makes its node work once for each value; of two
//! lists the shorter one goes on with its last value.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_doc::{Bound, FieldDecl, Object, OnDelete, Snapshot, TypeKey, Value, ValueType};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::error::codes;
use crate::expr::{DataType, Evaluated, Formula};
use crate::schedule::{self, Category, Cell};
use crate::types::{self, node_graph as at};
use crate::{sheet_layout, spatial, work_item};

/// The version of the text written and read.
const VERSION: u32 = 1;
/// The largest text of a graph in bytes.
pub const MAX_TEXT: u64 = 4 * 1024 * 1024;
/// The most nodes of a graph.
pub const MAX_NODES: usize = 1000;
/// The most wires of a graph.
pub const MAX_WIRES: usize = 5000;
/// The most values the nodes of a graph give together.
pub const MAX_VALUES: usize = 200_000;
/// The most lists inside each other.
const MAX_DEPTH: usize = 8;
/// The most elements a run may make.
pub const MAX_MADE: usize = 20_000;
/// The kind of the nodes that run a command.
pub const COMMAND: &str = "command";
/// The key of the element list of an `elements` node.
pub const ELEMENTS: &str = "elements";

/// A box of a graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// Its number in the graph.
    pub id: u32,
    /// What it does: the key of one of [`KINDS`] or [`COMMAND`].
    pub kind: String,
    /// The formula, the category or the command.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub what: String,
    /// The name the person gave it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// Where it stands on the canvas.
    pub at: [f64; 2],
    /// The values of inputs that no wire reaches.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Json>,
    /// Whether its value is asked for beside the run button.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asked: bool,
}

/// A wire from an output to an input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wire {
    /// The node it starts at.
    pub from: u32,
    /// The output it starts at.
    pub output: String,
    /// The node it ends at.
    pub to: u32,
    /// The input it ends at.
    pub input: String,
}

/// Nodes and wires.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    version: u32,
    /// The nodes; a later one is drawn over an earlier one.
    pub nodes: Vec<Node>,
    /// The wires.
    #[serde(default)]
    pub wires: Vec<Wire>,
}

impl Default for Graph {
    fn default() -> Self {
        Self {
            version: VERSION,
            nodes: Vec::new(),
            wires: Vec::new(),
        }
    }
}

impl Graph {
    /// A graph without nodes.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The graph written by [`Self::to_text`].
    ///
    /// # Errors
    /// `ab.model.graph_unreadable` for text that is no graph this version reads, for a wire
    /// without its nodes and for an input that two wires reach.
    pub fn parse(text: &str) -> Result<Self> {
        let unreadable = || Error::new(codes::GRAPH_UNREADABLE);
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_TEXT {
            return Err(unreadable());
        }
        let graph: Self = serde_json::from_str(text).map_err(|_| unreadable())?;
        let ids: BTreeSet<u32> = graph.nodes.iter().map(|n| n.id).collect();
        let inputs: BTreeSet<(u32, &str)> = graph
            .wires
            .iter()
            .map(|w| (w.to, w.input.as_str()))
            .collect();
        let good = graph.version == VERSION
            && graph.nodes.len() <= MAX_NODES
            && graph.wires.len() <= MAX_WIRES
            && ids.len() == graph.nodes.len()
            && inputs.len() == graph.wires.len()
            && graph
                .wires
                .iter()
                .all(|w| ids.contains(&w.from) && ids.contains(&w.to));
        good.then_some(graph).ok_or_else(unreadable)
    }

    /// The text the graph is kept as.
    #[must_use]
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// The node with a number.
    #[must_use]
    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Puts a node on the canvas and gives its number.
    pub fn add(&mut self, kind: &str, what: &str, at: [f64; 2]) -> u32 {
        let id = self
            .nodes
            .iter()
            .map(|n| n.id)
            .max()
            .map_or(1, |m| m.saturating_add(1));
        self.nodes.push(Node {
            id,
            kind: kind.to_owned(),
            what: what.to_owned(),
            label: String::new(),
            at,
            values: BTreeMap::new(),
            asked: false,
        });
        id
    }

    /// Takes nodes away with their wires.
    pub fn remove(&mut self, ids: &BTreeSet<u32>) {
        self.nodes.retain(|n| !ids.contains(&n.id));
        self.wires
            .retain(|w| !ids.contains(&w.from) && !ids.contains(&w.to));
    }

    /// Joins an output to an input, in place of the wire that reached the input before.
    ///
    /// # Errors
    /// `ab.model.graph_loop` when the output depends on the input already; nothing changes then.
    pub fn connect(&mut self, wire: Wire) -> Result<()> {
        let mut next = self.clone();
        next.wires
            .retain(|w| (w.to, &w.input) != (wire.to, &wire.input));
        next.wires.push(wire);
        next.order()?;
        *self = next;
        Ok(())
    }

    /// The nodes in an order in which each comes after what it needs, the ones that change
    /// nothing as early as they can.
    ///
    /// # Errors
    /// `ab.model.graph_loop` for nodes that need each other.
    pub fn order(&self) -> Result<Vec<&Node>> {
        let mut out: Vec<&Node> = Vec::with_capacity(self.nodes.len());
        let mut waits: BTreeMap<u32, usize> = self.nodes.iter().map(|n| (n.id, 0)).collect();
        for w in &self.wires {
            *waits.entry(w.to).or_default() += 1;
        }
        // Commands run in the order they were put on the canvas when no wire says otherwise.
        let rank = |n: &Node| (n.kind == COMMAND, n.id);
        let mut ready: BTreeSet<(bool, u32)> = self
            .nodes
            .iter()
            .filter(|n| waits.get(&n.id) == Some(&0))
            .map(rank)
            .collect();
        while let Some((_, id)) = ready.pop_first() {
            out.extend(self.node(id));
            for w in self.wires.iter().filter(|w| w.from == id) {
                if let Some(left) = waits.get_mut(&w.to) {
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        ready.extend(self.node(w.to).map(rank));
                    }
                }
            }
        }
        if out.len() == self.nodes.len() {
            Ok(out)
        } else {
            Err(Error::new(codes::GRAPH_LOOP))
        }
    }
}

/// What a node gives.
#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    /// No value.
    Nothing,
    /// A number; lengths are in meters, angles in degrees.
    Number(f64),
    /// A text.
    Text(String),
    /// A truth value.
    Switch(bool),
    /// A place in plan, in meters.
    Point([f64; 2]),
    /// An object of the document.
    Element(ObjectId),
    /// Several of them.
    List(Arc<Vec<Data>>),
}

impl Data {
    /// A list.
    #[must_use]
    pub fn list(items: Vec<Self>) -> Self {
        Self::List(Arc::new(items))
    }

    /// How many lists are inside each other.
    #[must_use]
    pub fn depth(&self) -> usize {
        let (mut depth, mut data) = (0, self);
        while let Self::List(items) = data {
            depth += 1;
            let Some(first) = items.first() else { break };
            data = first;
        }
        depth
    }

    /// The value a person typed: two or three numbers are a place.
    #[must_use]
    pub fn of(value: &Json) -> Self {
        match value {
            Json::Null => Self::Nothing,
            Json::Bool(b) => Self::Switch(*b),
            Json::Number(n) => n.as_f64().map_or(Self::Nothing, Self::Number),
            Json::String(t) => Self::Text(t.clone()),
            Json::Array(items) => match items.as_slice() {
                [Json::Number(x), Json::Number(y)] => Self::Point([
                    x.as_f64().unwrap_or_default(),
                    y.as_f64().unwrap_or_default(),
                ]),
                items => Self::list(items.iter().map(Self::of).collect()),
            },
            Json::Object(_) => Self::Nothing,
        }
    }

    /// Every value that is no list, in order.
    #[must_use]
    pub fn flat(&self) -> Vec<Self> {
        let (mut out, mut left) = (Vec::new(), vec![self]);
        while let Some(data) = left.pop() {
            match data {
                Self::List(items) => left.extend(items.iter().rev()),
                Self::Nothing => {}
                other => out.push(other.clone()),
            }
        }
        out
    }

    fn size(&self) -> usize {
        match self {
            Self::List(items) => items.iter().map(Self::size).sum::<usize>() + 1,
            _ => 1,
        }
    }
}

/// What an input takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// Anything.
    Any,
    /// A number.
    Number,
    /// A text.
    Text,
    /// A truth value.
    Switch,
    /// A place in plan.
    Point,
    /// An object of the document.
    Element,
}

/// An input of a node.
#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    /// Its name.
    pub name: String,
    /// What one value of it is.
    pub want: Want,
    /// How many lists are around that value; `usize::MAX` takes whatever comes.
    pub depth: usize,
    /// The value without a wire.
    pub default: Json,
    /// Whether the node does nothing without a value.
    pub needed: bool,
}

type Input = (&'static str, Want, usize, Option<f64>);

/// A kind of node.
#[derive(Debug, Clone, Copy)]
pub struct Kind {
    /// Its key.
    pub key: &'static str,
    /// The part of the menu it is in.
    pub part: Part,
    inputs: &'static [Input],
    /// The names of what it gives.
    pub outputs: &'static [&'static str],
}

/// The parts of the menu of nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Values to set.
    Input,
    /// Numbers and lists.
    List,
    /// Points.
    Point,
    /// Elements of the model.
    Element,
}

const fn kind(
    key: &'static str,
    part: Part,
    inputs: &'static [Input],
    outputs: &'static [&'static str],
) -> Kind {
    Kind {
        key,
        part,
        inputs,
        outputs,
    }
}

/// The nodes that change nothing.
pub const KINDS: [Kind; 31] = {
    use Want::{Any, Element, Number, Point, Switch, Text};
    const ALL: usize = usize::MAX;
    [
        kind(
            "number",
            Part::Input,
            &[("value", Number, 0, Some(1.0))],
            &["number"],
        ),
        kind("text", Part::Input, &[("value", Text, 0, None)], &["text"]),
        kind(
            "switch",
            Part::Input,
            &[("value", Switch, 0, None)],
            &["switch"],
        ),
        kind(
            "point",
            Part::Input,
            &[("value", Point, 0, None)],
            &["point"],
        ),
        kind(ELEMENTS, Part::Input, &[], &["elements"]),
        kind("formula", Part::List, &[], &["value"]),
        kind(
            "series",
            Part::List,
            &[
                ("start", Number, 0, Some(0.0)),
                ("step", Number, 0, Some(1.0)),
                ("count", Number, 0, Some(5.0)),
            ],
            &["numbers"],
        ),
        kind(
            "range",
            Part::List,
            &[
                ("from", Number, 0, Some(0.0)),
                ("to", Number, 0, Some(10.0)),
                ("count", Number, 0, Some(5.0)),
            ],
            &["numbers"],
        ),
        kind(
            "join",
            Part::List,
            &[
                ("a", Any, ALL, None),
                ("b", Any, ALL, None),
                ("c", Any, ALL, None),
                ("d", Any, ALL, None),
            ],
            &["list"],
        ),
        kind(
            "item",
            Part::List,
            &[("list", Any, 1, None), ("index", Number, 0, Some(0.0))],
            &["item"],
        ),
        kind("count", Part::List, &[("list", Any, 1, None)], &["count"]),
        kind(
            "total",
            Part::List,
            &[("numbers", Number, 1, None)],
            &["total", "least", "most", "mean"],
        ),
        kind(
            "flatten",
            Part::List,
            &[("list", Any, ALL, None)],
            &["list"],
        ),
        kind("reverse", Part::List, &[("list", Any, 1, None)], &["list"]),
        kind(
            "sort",
            Part::List,
            &[("list", Any, 1, None), ("by", Number, 1, None)],
            &["list"],
        ),
        kind(
            "repeat",
            Part::List,
            &[("value", Any, 0, None), ("count", Number, 0, Some(5.0))],
            &["list"],
        ),
        kind(
            "keep",
            Part::List,
            &[("list", Any, 1, None), ("test", Switch, 1, None)],
            &["kept", "others"],
        ),
        kind(
            "choose",
            Part::List,
            &[
                ("test", Switch, 0, None),
                ("yes", Any, 0, None),
                ("no", Any, 0, None),
            ],
            &["value"],
        ),
        kind(
            "point_of",
            Part::Point,
            &[("x", Number, 0, Some(0.0)), ("y", Number, 0, Some(0.0))],
            &["point"],
        ),
        kind(
            "coordinates",
            Part::Point,
            &[("point", Point, 0, None)],
            &["x", "y"],
        ),
        kind(
            "shift",
            Part::Point,
            &[
                ("point", Point, 0, None),
                ("x", Number, 0, Some(0.0)),
                ("y", Number, 0, Some(0.0)),
            ],
            &["point"],
        ),
        kind(
            "turn",
            Part::Point,
            &[
                ("point", Point, 0, None),
                ("center", Point, 0, None),
                ("angle", Number, 0, Some(90.0)),
            ],
            &["point"],
        ),
        kind(
            "divide",
            Part::Point,
            &[
                ("from", Point, 0, None),
                ("to", Point, 0, None),
                ("count", Number, 0, Some(5.0)),
            ],
            &["points"],
        ),
        kind(
            "grid",
            Part::Point,
            &[
                ("origin", Point, 0, None),
                ("columns", Number, 0, Some(4.0)),
                ("rows", Number, 0, Some(3.0)),
                ("x", Number, 0, Some(5.0)),
                ("y", Number, 0, Some(5.0)),
            ],
            &["points"],
        ),
        kind(
            "circle",
            Part::Point,
            &[
                ("center", Point, 0, None),
                ("radius", Number, 0, Some(5.0)),
                ("count", Number, 0, Some(12.0)),
                ("start", Number, 0, Some(0.0)),
            ],
            &["points"],
        ),
        kind(
            "rectangle",
            Part::Point,
            &[
                ("origin", Point, 0, None),
                ("width", Number, 0, Some(8.0)),
                ("depth", Number, 0, Some(6.0)),
            ],
            &["points"],
        ),
        kind(
            "segments",
            Part::Point,
            &[("points", Point, 1, None), ("closed", Switch, 0, Some(1.0))],
            &["starts", "ends"],
        ),
        kind(
            "distance",
            Part::Point,
            &[("from", Point, 0, None), ("to", Point, 0, None)],
            &["distance", "angle"],
        ),
        kind(
            "category",
            Part::Element,
            &[("filter", Text, 0, None)],
            &["elements"],
        ),
        kind(
            "value",
            Part::Element,
            &[("elements", Element, 1, None), ("name", Text, 0, None)],
            &["values"],
        ),
        kind(
            "place",
            Part::Element,
            &[("elements", Element, 1, None)],
            &["points"],
        ),
    ]
};

/// The kind with a key.
#[must_use]
pub fn kind_of(key: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.key == key)
}

/// Inputs whose absence means something: all others without a default are needed.
const OPTIONAL: [(&str, &str); 8] = [
    ("text", "value"),
    ("switch", "value"),
    ("join", "a"),
    ("join", "b"),
    ("join", "c"),
    ("join", "d"),
    ("category", "filter"),
    ("sort", "by"),
];

/// The inputs of a node that runs no command. Those of a formula are the names in it.
#[must_use]
pub fn ports(node: &Node) -> Vec<Port> {
    if node.kind == "formula" {
        let names = Formula::new(&node.what, None).map(|f| f.names());
        return names
            .unwrap_or_default()
            .into_iter()
            .map(|name| Port {
                name,
                want: Want::Any,
                depth: 0,
                default: json!(0.0),
                needed: true,
            })
            .collect();
    }
    let Some(kind) = kind_of(&node.kind) else {
        return Vec::new();
    };
    kind.inputs
        .iter()
        .map(|(name, want, depth, default)| Port {
            name: (*name).to_owned(),
            want: *want,
            depth: *depth,
            default: match (want, default, depth) {
                (Want::Switch, d, 0) => json!(d.is_some()),
                (_, Some(v), _) => json!(v),
                (Want::Point, None, 0) => json!([0.0, 0.0]),
                (Want::Text, None, 0) => json!(""),
                _ => Json::Null,
            },
            needed: !OPTIONAL.contains(&(kind.key, name)),
        })
        .collect()
}

/// What nodes gave, by the names of their outputs.
pub type Given = BTreeMap<String, Data>;

fn many(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn too_many() -> Error {
    Error::new(codes::GRAPH_TOO_MANY).with_arg("max", many(MAX_VALUES))
}

fn wrong(input: &str) -> Error {
    Error::new(codes::GRAPH_INPUT).with_arg("name", input.to_owned())
}

/// The values that reach the inputs `ports` of `node`, from `done` and from what was typed.
///
/// # Errors
/// `ab.model.graph_waits` when a node before it gave nothing, `ab.model.graph_input` for an input
/// that needs a value and has none.
pub fn gather(
    graph: &Graph,
    node: &Node,
    ports: &[Port],
    done: &BTreeMap<u32, Result<Given>>,
) -> Result<Vec<Data>> {
    ports
        .iter()
        .map(|port| {
            let wire = graph
                .wires
                .iter()
                .find(|w| w.to == node.id && w.input == port.name);
            let data = if let Some(wire) = wire {
                match done.get(&wire.from) {
                    Some(Ok(given)) => given.get(&wire.output).cloned(),
                    _ => None,
                }
                .ok_or_else(|| Error::new(codes::GRAPH_WAITS))?
            } else {
                Data::of(node.values.get(&port.name).unwrap_or(&port.default))
            };
            if port.needed && data == Data::Nothing {
                return Err(wrong(&port.name));
            }
            Ok(data)
        })
        .collect()
}

/// Calls `work` once, or once for each value of the inputs that hold more lists than `depths`
/// says, and gives its `outputs` values, or as many lists of them.
///
/// # Errors
/// The errors of `work`; `ab.model.graph_too_many` past [`MAX_VALUES`], counted in `spent`.
pub fn each(
    inputs: &[(Data, usize)],
    outputs: usize,
    spent: &mut usize,
    work: &mut dyn FnMut(&[Data]) -> Result<Vec<Data>>,
) -> Result<Vec<Data>> {
    lists(inputs, outputs, spent, work, 0)
}

fn lists(
    inputs: &[(Data, usize)],
    outputs: usize,
    spent: &mut usize,
    work: &mut dyn FnMut(&[Data]) -> Result<Vec<Data>>,
    level: usize,
) -> Result<Vec<Data>> {
    let deeper: Vec<Option<&Arc<Vec<Data>>>> = inputs
        .iter()
        .map(|(data, wanted)| match data {
            Data::List(items) if data.depth() > *wanted => Some(items),
            _ => None,
        })
        .collect();
    let Some(longest) = deeper.iter().flatten().map(|l| l.len()).max() else {
        let ready: Vec<Data> = inputs
            .iter()
            .map(|(data, wanted)| {
                let mut data = data.clone();
                if data != Data::Nothing && *wanted != usize::MAX {
                    for _ in data.depth()..*wanted {
                        data = Data::list(vec![data]);
                    }
                }
                data
            })
            .collect();
        let out = work(&ready)?;
        *spent += out.iter().map(Data::size).sum::<usize>();
        return if *spent > MAX_VALUES {
            Err(too_many())
        } else {
            Ok(out)
        };
    };
    if level >= MAX_DEPTH {
        return Err(too_many());
    }
    // An empty list means that there is nothing to do, however long the others are.
    let empty = deeper.iter().flatten().any(|l| l.is_empty());
    let mut all = vec![Vec::new(); outputs];
    for k in 0..if empty { 0 } else { longest } {
        let one: Vec<(Data, usize)> = inputs
            .iter()
            .zip(&deeper)
            .map(|((data, wanted), list)| {
                let item = list.and_then(|l| l.get(k).or(l.last()));
                (item.unwrap_or(data).clone(), *wanted)
            })
            .collect();
        let given = lists(&one, outputs, spent, work, level + 1)?;
        for (all, one) in all.iter_mut().zip(given) {
            all.push(one);
        }
    }
    Ok(all.into_iter().map(Data::list).collect())
}

type Row = BTreeMap<&'static str, Cell>;

/// The model that nodes read, each part of it once.
pub struct Reader<'a> {
    snapshot: &'a Snapshot,
    skip: &'a BTreeSet<ObjectId>,
    rows: BTreeMap<&'static str, Arc<Vec<(ObjectId, Row)>>>,
    rooms: Option<Vec<crate::room::Entry>>,
    spent: usize,
}

impl<'a> Reader<'a> {
    /// Reads `snapshot` as if the elements `skip` were not there: a graph does not see what its
    /// own last run made, since the next run replaces that.
    #[must_use]
    pub fn new(snapshot: &'a Snapshot, skip: &'a BTreeSet<ObjectId>) -> Self {
        Self {
            snapshot,
            skip,
            rows: BTreeMap::new(),
            rooms: None,
            spent: 0,
        }
    }

    /// How many values were given so far; see [`each`].
    pub fn spent(&mut self) -> &mut usize {
        &mut self.spent
    }

    fn rows(&mut self, category: Category) -> Arc<Vec<(ObjectId, Row)>> {
        Arc::clone(self.rows.entry(category.name()).or_insert_with(|| {
            let rows = schedule::source_rows(self.snapshot, category, None, false);
            Arc::new(rows.into_iter().map(|(id, row, _)| (id, row)).collect())
        }))
    }

    /// What a node that runs no command gives.
    ///
    /// # Errors
    /// `ab.model.graph_input` for a value an input does not take, `ab.model.graph_kind` for a
    /// kind of node this version does not have, the errors of a formula.
    pub fn compute(&mut self, node: &Node, inputs: &[Data]) -> Result<Given> {
        let kind = kind_of(&node.kind).ok_or_else(|| Error::new(codes::GRAPH_KIND))?;
        let ports = ports(node);
        let laced: Vec<(Data, usize)> = inputs
            .iter()
            .cloned()
            .zip(ports.iter().map(|p| p.depth))
            .collect();
        let mut spent = self.spent;
        let formula = (node.kind == "formula")
            .then(|| Formula::new(&node.what, None))
            .transpose()?;
        let given = each(&laced, kind.outputs.len(), &mut spent, &mut |values| {
            let taken = Taken {
                ports: &ports,
                values,
            };
            if let Some(formula) = &formula {
                return calculate(formula, &taken).map(|v| vec![v]);
            }
            match kind.part {
                Part::Input if kind.key == ELEMENTS => Ok(vec![self.listed(node)]),
                Part::Input => match values.first() {
                    Some(Data::Nothing) | None => Err(wrong("value")),
                    Some(value) => Ok(vec![value.clone()]),
                },
                Part::List => list_node(kind.key, &taken),
                Part::Point => point_node(kind.key, &taken),
                Part::Element => self.element_node(node, &taken),
            }
        });
        self.spent = spent;
        let names = kind.outputs.iter().map(|n| (*n).to_owned());
        Ok(names.zip(given?).collect())
    }

    /// The chosen elements that are still there.
    fn listed(&self, node: &Node) -> Data {
        let ids = node.values.get(ELEMENTS).and_then(Json::as_array);
        Data::list(
            ids.into_iter()
                .flatten()
                .filter_map(|v| v.as_str()?.parse().ok())
                .filter(|id| spatial::get(self.snapshot, *id).is_some())
                .map(Data::Element)
                .collect(),
        )
    }

    fn element_node(&mut self, node: &Node, taken: &Taken<'_>) -> Result<Vec<Data>> {
        match node.kind.as_str() {
            "category" => {
                let category = work_item::source_of(&node.what)
                    .ok_or_else(|| Error::new(codes::GRAPH_INPUT).with_arg("name", "category"))?;
                let filter = taken.text(0)?;
                let filter = (!filter.trim().is_empty())
                    .then(|| Formula::new(&filter, None))
                    .transpose()?;
                let measures: Vec<_> = category
                    .columns()
                    .iter()
                    .map(|c| (c.key, c.measure))
                    .collect();
                let mut out = Vec::new();
                for (id, row) in self.rows(category).iter() {
                    let kept = match &filter {
                        Some(f) => matches!(
                            f.evaluate(&schedule::lookup(row, &measures), DataType::Boolean)?,
                            Evaluated::Bool(true)
                        ),
                        None => true,
                    };
                    if kept && !self.skip.contains(id) && spatial::get(self.snapshot, *id).is_some()
                    {
                        out.push(Data::Element(*id));
                    }
                }
                Ok(vec![Data::list(out)])
            }
            "value" => {
                let name = taken.text(1)?;
                let mut out = Vec::new();
                for id in taken.elements(0)? {
                    out.push(self.value(id, &name)?);
                }
                Ok(vec![Data::list(out)])
            }
            "place" => {
                let mut out = Vec::new();
                for id in taken.elements(0)? {
                    let at = self.place(id).ok_or_else(|| wrong("elements"))?;
                    out.push(Data::Point(at));
                }
                Ok(vec![Data::list(out)])
            }
            _ => Err(Error::new(codes::GRAPH_KIND)),
        }
    }

    /// The value of a schedule column of an element.
    fn value(&mut self, id: ObjectId, name: &str) -> Result<Data> {
        let unknown =
            || Error::new(codes::SCHEDULE_FIELD_UNKNOWN).with_arg("field", name.to_owned());
        let kind = spatial::type_of(self.snapshot, id).ok_or_else(|| wrong("elements"))?;
        let category = work_item::SOURCES
            .iter()
            .map(|(c, ..)| *c)
            .find(|c| c.element_key() == kind && *c != Category::Materials)
            .ok_or_else(unknown)?;
        let column = column_of(category, name).ok_or_else(unknown)?;
        let rows = self.rows(category);
        let cell = rows
            .iter()
            .find(|(row, _)| *row == id)
            .and_then(|(_, row)| row.get(column));
        Ok(match cell {
            Some(Cell::Number(v)) => Data::Number(*v),
            Some(Cell::Text(t)) => Data::Text(t.clone()),
            Some(Cell::Bool(b)) => Data::Switch(*b),
            _ => Data::Text(String::new()),
        })
    }

    /// The middle of the plan of an element.
    fn place(&mut self, id: ObjectId) -> Option<[f64; 2]> {
        let rooms = self
            .rooms
            .get_or_insert_with(|| crate::pick::all_rooms(self.snapshot));
        let outline = crate::pick::outline(self.snapshot, rooms, id);
        let mut box_: Option<([f64; 2], [f64; 2])> = None;
        for [x, y, _] in outline.into_iter().flatten() {
            let (low, high) = box_.unwrap_or(([x, y], [x, y]));
            box_ = Some((
                [low[0].min(x), low[1].min(y)],
                [high[0].max(x), high[1].max(y)],
            ));
        }
        box_.map(|(low, high)| {
            [
                f64::midpoint(low[0], high[0]),
                f64::midpoint(low[1], high[1]),
            ]
        })
    }
}

/// The key of the column of `category` that `name` names, by its key or its header.
fn column_of(category: Category, name: &str) -> Option<&'static str> {
    let same = |other: &str| crate::names::same(other, name.trim());
    category.columns().iter().map(|c| c.key).find(|key| {
        same(key)
            || same(&sheet_layout::header(key, "en"))
            || same(&sheet_layout::header(key, "tr"))
    })
}

/// The values of one turn of a node with the inputs they belong to.
struct Taken<'a> {
    ports: &'a [Port],
    values: &'a [Data],
}

impl Taken<'_> {
    fn wrong(&self, at: usize) -> Error {
        wrong(self.ports.get(at).map_or("", |p| p.name.as_str()))
    }

    fn get(&self, at: usize) -> &Data {
        self.values.get(at).unwrap_or(&Data::Nothing)
    }

    fn number(&self, at: usize) -> Result<f64> {
        number(self.get(at)).ok_or_else(|| self.wrong(at))
    }

    fn whole(&self, at: usize) -> Result<usize> {
        let v = self.number(at)?.round();
        if (0.0..=1.0e9).contains(&v) {
            // The range is checked above.
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a whole number from 0 to 1e9"
            )]
            let whole = v as usize;
            Ok(whole)
        } else {
            Err(self.wrong(at))
        }
    }

    /// A number of values to make, within what a graph may hold.
    fn count(&self, at: usize) -> Result<usize> {
        self.whole(at)
            .and_then(|n| (n <= MAX_VALUES).then_some(n).ok_or_else(too_many))
    }

    fn text(&self, at: usize) -> Result<String> {
        match self.get(at) {
            Data::Text(t) => Ok(t.clone()),
            Data::Nothing => Ok(String::new()),
            _ => Err(self.wrong(at)),
        }
    }

    fn switch(&self, at: usize) -> Result<bool> {
        switch(self.get(at)).ok_or_else(|| self.wrong(at))
    }

    fn point(&self, at: usize) -> Result<[f64; 2]> {
        match self.get(at) {
            Data::Point(p) => Ok(*p),
            _ => Err(self.wrong(at)),
        }
    }

    fn list(&self, at: usize) -> &[Data] {
        match self.get(at) {
            Data::List(items) => items,
            _ => &[],
        }
    }

    fn elements(&self, at: usize) -> Result<Vec<ObjectId>> {
        self.list(at)
            .iter()
            .map(|d| match d {
                Data::Element(id) => Ok(*id),
                _ => Err(self.wrong(at)),
            })
            .collect()
    }
}

/// The number that a value is.
#[must_use]
pub fn number(data: &Data) -> Option<f64> {
    match data {
        Data::Number(v) => Some(*v),
        Data::Switch(b) => Some(f64::from(u8::from(*b))),
        Data::Text(t) => t.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
    .filter(|v| v.is_finite())
}

/// The truth value that a value is.
#[must_use]
pub fn switch(data: &Data) -> Option<bool> {
    match data {
        Data::Switch(b) => Some(*b),
        Data::Number(v) => Some(*v != 0.0),
        _ => None,
    }
}

/// A formula gives whatever its text gives; a length written with a unit is in meters.
fn calculate(formula: &Formula, taken: &Taken<'_>) -> Result<Data> {
    let names = |name: &str| {
        let at = taken.ports.iter().position(|p| p.name == name);
        let value = at.map(|at| match taken.get(at) {
            Data::Number(v) => Ok(Evaluated::Number(*v).to_solve(DataType::Number)),
            Data::Text(t) => Ok(Evaluated::Text(t.clone()).to_solve(DataType::Text)),
            Data::Switch(b) => Ok(Evaluated::Bool(*b).to_solve(DataType::Boolean)),
            _ => Err(taken.wrong(at)),
        });
        value.transpose()
    };
    let mut first = None;
    for data in [
        DataType::Number,
        DataType::Length,
        DataType::Area,
        DataType::Volume,
        DataType::Boolean,
        DataType::Text,
    ] {
        match formula.evaluate(&names, data) {
            Ok(Evaluated::Number(v)) => return Ok(Data::Number(v)),
            Ok(Evaluated::Bool(b)) => return Ok(Data::Switch(b)),
            Ok(Evaluated::Text(t)) => return Ok(Data::Text(t)),
            Err(e) => first = first.or(Some(e)),
        }
    }
    Err(first.unwrap_or_else(|| wrong("formula")))
}

/// A whole number of steps as a factor.
fn times(n: usize) -> f64 {
    u32::try_from(n).map_or(f64::from(u32::MAX), f64::from)
}

/// `count` numbers from `from` to `to`, both among them.
fn between(from: f64, to: f64, count: usize) -> impl Iterator<Item = f64> {
    let last = times(count.saturating_sub(1).max(1));
    (0..count).map(move |k| from + (to - from) * times(k) / last)
}

fn list_node(key: &str, taken: &Taken<'_>) -> Result<Vec<Data>> {
    let numbers = |items: Vec<f64>| Data::list(items.into_iter().map(Data::Number).collect());
    Ok(vec![match key {
        "series" => {
            let (start, step) = (taken.number(0)?, taken.number(1)?);
            let count = taken.count(2)?;
            numbers((0..count).map(|k| start + step * times(k)).collect())
        }
        "range" => {
            let (from, to) = (taken.number(0)?, taken.number(1)?);
            numbers(between(from, to, taken.count(2)?).collect())
        }
        "join" => Data::list(
            taken
                .values
                .iter()
                .flat_map(|data| match data {
                    Data::List(items) => items.to_vec(),
                    Data::Nothing => Vec::new(),
                    other => vec![other.clone()],
                })
                .collect(),
        ),
        "item" => {
            let list = taken.list(0);
            // Past the end the list begins again, and -1 is its last value.
            let len = i64::try_from(list.len()).unwrap_or(i64::MAX).max(1);
            let index = taken.number(1)?.round().clamp(-1.0e9, 1.0e9);
            #[allow(clippy::cast_possible_truncation, reason = "clamped above")]
            let index = (index as i64).rem_euclid(len);
            usize::try_from(index)
                .ok()
                .and_then(|k| list.get(k))
                .cloned()
                .ok_or_else(|| taken.wrong(0))?
        }
        "count" => Data::Number(times(taken.list(0).len())),
        "total" => {
            let all: Option<Vec<f64>> = taken.list(0).iter().map(number).collect();
            let all = all.ok_or_else(|| taken.wrong(0))?;
            let total: f64 = all.iter().sum();
            let least = all.iter().copied().reduce(f64::min).unwrap_or(0.0);
            let most = all.iter().copied().reduce(f64::max).unwrap_or(0.0);
            let mean = total / times(all.len().max(1));
            return Ok([total, least, most, mean].map(Data::Number).to_vec());
        }
        "flatten" => Data::list(taken.get(0).flat()),
        "reverse" => Data::list(taken.list(0).iter().rev().cloned().collect()),
        "sort" => sorted(taken)?,
        "repeat" => Data::list(vec![taken.get(0).clone(); taken.count(1)?]),
        "keep" => {
            let tests = taken.list(1);
            let (mut kept, mut others) = (Vec::new(), Vec::new());
            for (k, item) in taken.list(0).iter().enumerate() {
                let test = tests.get(k).or(tests.last()).and_then(switch);
                if test.ok_or_else(|| taken.wrong(1))? {
                    kept.push(item.clone());
                } else {
                    others.push(item.clone());
                }
            }
            return Ok(vec![Data::list(kept), Data::list(others)]);
        }
        "choose" => taken.get(if taken.switch(0)? { 1 } else { 2 }).clone(),
        _ => return Err(Error::new(codes::GRAPH_KIND)),
    }])
}

/// The list in the order of its values, or of the numbers beside it.
fn sorted(taken: &Taken<'_>) -> Result<Data> {
    let list = taken.list(0);
    let by = taken.list(1);
    if by.is_empty() {
        let mut out = list.to_vec();
        out.sort_by(|a, b| match (a, b) {
            (Data::Text(a), Data::Text(b)) => schedule::natural(a, b),
            _ => number(a)
                .unwrap_or(f64::MAX)
                .total_cmp(&number(b).unwrap_or(f64::MAX)),
        });
        return Ok(Data::list(out));
    }
    let keys: Option<Vec<f64>> = by.iter().map(number).collect();
    let keys = keys
        .filter(|k| k.len() == list.len())
        .ok_or_else(|| taken.wrong(1))?;
    let mut out: Vec<(f64, &Data)> = keys.into_iter().zip(list).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(Data::list(
        out.into_iter().map(|(_, d)| d.clone()).collect(),
    ))
}

/// The nodes that make several points of a shape.
fn shape_points(key: &str, taken: &Taken<'_>) -> Result<Data> {
    let points = |items: Vec<[f64; 2]>| Data::list(items.into_iter().map(Data::Point).collect());
    Ok(match key {
        "divide" => {
            let ([x0, y0], [x1, y1]) = (taken.point(0)?, taken.point(1)?);
            let t = between(0.0, 1.0, taken.count(2)?);
            points(
                t.map(|t| [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t])
                    .collect(),
            )
        }
        "grid" => {
            let [x, y] = taken.point(0)?;
            let (columns, rows) = (taken.count(1)?, taken.count(2)?);
            let (dx, dy) = (taken.number(3)?, taken.number(4)?);
            if columns.saturating_mul(rows) > MAX_VALUES {
                return Err(too_many());
            }
            points(
                (0..rows)
                    .flat_map(|r| (0..columns).map(move |c| (c, r)))
                    .map(|(c, r)| [x + dx * times(c), y + dy * times(r)])
                    .collect(),
            )
        }
        "circle" => {
            let [x, y] = taken.point(0)?;
            let (radius, count) = (taken.number(1)?, taken.count(2)?);
            let start = taken.number(3)?.to_radians();
            points(
                (0..count)
                    .map(|k| start + std::f64::consts::TAU * times(k) / times(count))
                    .map(|a| [x + radius * a.cos(), y + radius * a.sin()])
                    .collect(),
            )
        }
        "rectangle" => {
            let [x, y] = taken.point(0)?;
            let (w, d) = (taken.number(1)?, taken.number(2)?);
            points(vec![[x, y], [x + w, y], [x + w, y + d], [x, y + d]])
        }
        _ => return Err(Error::new(codes::GRAPH_KIND)),
    })
}

fn point_node(key: &str, taken: &Taken<'_>) -> Result<Vec<Data>> {
    let out = match key {
        "point_of" => Data::Point([taken.number(0)?, taken.number(1)?]),
        "coordinates" => {
            let [x, y] = taken.point(0)?;
            return Ok(vec![Data::Number(x), Data::Number(y)]);
        }
        "shift" => {
            let [x, y] = taken.point(0)?;
            Data::Point([x + taken.number(1)?, y + taken.number(2)?])
        }
        "turn" => {
            let ([x, y], [cx, cy]) = (taken.point(0)?, taken.point(1)?);
            let (sin, cos) = taken.number(2)?.to_radians().sin_cos();
            let (x, y) = (x - cx, y - cy);
            Data::Point([cx + x * cos - y * sin, cy + x * sin + y * cos])
        }
        "segments" => {
            let starts = taken.list(0);
            let mut ends: Vec<Data> = starts.iter().skip(1).cloned().collect();
            let mut starts = starts.to_vec();
            if taken.switch(1)? && starts.len() > 2 {
                ends.extend(starts.first().cloned());
            } else {
                starts.pop();
            }
            return Ok(vec![Data::list(starts), Data::list(ends)]);
        }
        "distance" => {
            let ([x0, y0], [x1, y1]) = (taken.point(0)?, taken.point(1)?);
            let (dx, dy) = (x1 - x0, y1 - y0);
            return Ok(vec![
                Data::Number(dx.hypot(dy)),
                Data::Number(dy.atan2(dx).to_degrees()),
            ]);
        }
        _ => shape_points(key, taken)?,
    };
    Ok(vec![out])
}

/// The declaration of the record's fields.
#[must_use]
pub fn fields() -> Vec<FieldDecl> {
    let mut made = types::reference_to(types::ELEMENTS[0]);
    made.targets = types::ELEMENTS
        .iter()
        .filter_map(|k| TypeKey::new(*k).ok())
        .collect();
    made.rule.on_delete = OnDelete::Clear;
    made.rule.cardinality = arc_doc::Cardinality::Optional;
    vec![
        types::name_field("identity"),
        FieldDecl::new("text", ValueType::String)
            .optional()
            .with_bound(Bound::Length { max: MAX_TEXT })
            .in_aspect("data"),
        FieldDecl::new(
            "made",
            ValueType::List(Box::new(ValueType::Record(vec![
                FieldDecl::new("object", ValueType::Reference(made)).optional(),
            ]))),
        )
        .with_bound(Bound::Length {
            max: MAX_MADE as u64,
        })
        .optional()
        .in_aspect("data"),
    ]
}

/// The graph of a record; an empty one when it cannot be read.
#[must_use]
pub fn of(object: &Object) -> Graph {
    types::text(&object.values, at::TEXT)
        .and_then(|t| Graph::parse(t).ok())
        .unwrap_or_default()
}

/// The elements that the last run of a record's graph made and that are still there.
#[must_use]
pub fn made(object: &Object) -> BTreeSet<ObjectId> {
    let Some(Some(Value::List(items))) = object.values.get(at::MADE) else {
        return BTreeSet::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Value::Record(fields) => match fields.first() {
                Some(Some(Value::Reference(id))) => Some(*id),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The value of the field `made`; absent when empty.
#[must_use]
pub fn made_value(ids: &BTreeSet<ObjectId>) -> Option<Value> {
    (!ids.is_empty()).then(|| {
        Value::List(
            ids.iter()
                .map(|id| Value::Record(vec![Some(Value::Reference(*id))]))
                .collect(),
        )
    })
}

/// The problem of the graph record `object`, for the model's commit validator.
#[must_use]
pub fn problem(object: &Object) -> Option<Error> {
    types::text(&object.values, at::TEXT).and_then(|t| Graph::parse(t).err())
}

/// The graphs of a project, by name.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Arc<Object>> {
    let mut out = spatial::objects(snapshot, types::NODE_GRAPH);
    out.sort_by(|a, b| {
        schedule::natural(
            types::text(&a.values, at::NAME).unwrap_or_default(),
            types::text(&b.values, at::NAME).unwrap_or_default(),
        )
        .then(a.id.cmp(&b.id))
    });
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    fn numbers(v: &[f64]) -> Data {
        Data::list(v.iter().copied().map(Data::Number).collect())
    }

    #[test]
    fn a_list_makes_a_node_work_for_each_value_and_the_shorter_one_repeats_its_last() {
        let inputs = [(numbers(&[1.0, 2.0, 3.0]), 0), (numbers(&[10.0, 20.0]), 0)];
        let add =
            &mut |v: &[Data]| Ok(vec![Data::Number(v.iter().filter_map(number).sum::<f64>())]);
        let out = each(&inputs, 1, &mut 0, add).unwrap();
        assert_eq!(out, vec![numbers(&[11.0, 22.0, 23.0])]);
        let none = [(numbers(&[]), 0), (numbers(&[1.0, 2.0]), 0)];
        assert_eq!(each(&none, 1, &mut 0, add).unwrap(), vec![numbers(&[])]);
    }

    #[test]
    fn nodes_run_after_what_they_need_and_a_loop_is_refused() {
        let mut g = Graph::new();
        let make = g.add(COMMAND, "archbuilder.column.create", [0.0, 0.0]);
        let (a, b) = (
            g.add("series", "", [0.0, 0.0]),
            g.add("reverse", "", [0.0; 2]),
        );
        let wire = |from, output: &str, to, input: &str| Wire {
            from,
            output: output.to_owned(),
            to,
            input: input.to_owned(),
        };
        g.connect(wire(a, "numbers", b, "list")).unwrap();
        g.connect(wire(b, "list", make, "rotation")).unwrap();
        let order: Vec<u32> = g.order().unwrap().iter().map(|n| n.id).collect();
        assert_eq!(order, vec![a, b, make]);
        let before = g.clone();
        assert!(g.connect(wire(b, "list", a, "start")).is_err());
        assert_eq!(g, before);
        assert_eq!(Graph::parse(&g.to_text()).unwrap(), g);
        g.remove(&BTreeSet::from([a]));
        assert_eq!(g.wires.len(), 1);
    }

    #[test]
    fn every_kind_of_list_and_point_node_answers_with_its_defaults() {
        for kind in &KINDS {
            if matches!(kind.part, Part::Element | Part::Input) || kind.key == "formula" {
                continue;
            }
            let mut g = Graph::new();
            let id = g.add(kind.key, "", [0.0, 0.0]);
            let node = g.node(id).unwrap();
            let ports = ports(node);
            let values: Vec<Data> = ports
                .iter()
                .map(|p| match (Data::of(&p.default), p.want, p.depth) {
                    (Data::Nothing, Want::Point, 1) => {
                        Data::list(vec![Data::Point([0.0, 0.0]), Data::Point([3.0, 4.0])])
                    }
                    (Data::Nothing, Want::Switch, 1) => Data::list(vec![Data::Switch(true)]),
                    (Data::Nothing, _, 0) => Data::Number(1.0),
                    (Data::Nothing, ..) => numbers(&[2.0, 1.0]),
                    (value, ..) => value,
                })
                .collect();
            let taken = Taken {
                ports: &ports,
                values: &values,
            };
            let given = if kind.part == Part::List {
                list_node(kind.key, &taken)
            } else {
                point_node(kind.key, &taken)
            };
            assert_eq!(given.unwrap().len(), kind.outputs.len(), "{}", kind.key);
        }
    }

    #[test]
    fn a_formula_gives_numbers_texts_and_truth_values() {
        let value = |text: &str| {
            let formula = Formula::new(text, None).unwrap();
            let mut g = Graph::new();
            let id = g.add("formula", text, [0.0, 0.0]);
            let ports = ports(g.node(id).unwrap());
            let values = vec![Data::Number(3.0); ports.len()];
            calculate(
                &formula,
                &Taken {
                    ports: &ports,
                    values: &values,
                },
            )
            .unwrap()
        };
        assert_eq!(value("x * 2 + y"), Data::Number(9.0));
        assert_eq!(value("x > 2"), Data::Switch(true));
        assert_eq!(value("250 cm"), Data::Number(2.5));
        assert_eq!(value("\"a\""), Data::Text("a".to_owned()));
    }
}

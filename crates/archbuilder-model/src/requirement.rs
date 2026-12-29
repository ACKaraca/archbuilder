//! What the IFC file of a project has to say: rules for a category, kept with the project and
//! written as a file of information requirements (IDS 1.0).

use std::fmt::Write as _;

use arc_doc::Snapshot;
use serde::{Deserialize, Serialize};

use crate::classification::category;
use crate::spatial;
use crate::types::{self, project};
use crate::view::Category;

/// The most bytes of the rules in the project record.
pub const MAX_BYTES: u64 = 262_144;
/// The most rules of a project.
const MAX_RULES: usize = 2_000;
/// The longest text of a rule, in characters.
const MAX_TEXT: usize = 200;

/// What a rule asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A property of a property set or a quantity of a quantity set.
    #[default]
    Property,
    /// An attribute of the entity, such as `Name`.
    Attribute,
    /// A code of a classification system.
    Classification,
    /// A material.
    Material,
}

/// A rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    /// The key of the category it is for.
    pub category: String,
    /// What it asks for.
    pub kind: Kind,
    /// The property set, or the classification system.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub set: String,
    /// The name of the property or attribute.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The values that are allowed, parted by `|`; any when empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub value: String,
}

impl Rule {
    /// Whether the rule asks for something that can be checked.
    #[must_use]
    pub fn sound(&self) -> bool {
        let short = |t: &String| t.chars().count() <= MAX_TEXT && !t.chars().any(char::is_control);
        let (set, name) = (!self.set.trim().is_empty(), !self.name.trim().is_empty());
        category(&self.category).is_some()
            && [&self.set, &self.name, &self.value].into_iter().all(short)
            && match self.kind {
                Kind::Property => set && name,
                Kind::Attribute => name,
                Kind::Classification => set,
                Kind::Material => true,
            }
    }

    /// What the rule asks for, in the words of the file.
    #[must_use]
    pub fn title(&self) -> String {
        let what = match self.kind {
            Kind::Property => format!("{}.{}", self.set, self.name),
            Kind::Attribute => self.name.clone(),
            Kind::Classification => format!("Classification {}", self.set),
            Kind::Material => "Material".to_owned(),
        };
        let value = if self.value.is_empty() {
            String::new()
        } else {
            format!(" = {}", self.value)
        };
        format!("{}: {what}{value}", self.category)
    }
}

/// Whether `rules` can be kept.
#[must_use]
pub fn sound(rules: &[Rule]) -> bool {
    rules.len() <= MAX_RULES && rules.iter().all(Rule::sound)
}

/// The rules the project keeps.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Rule> {
    spatial::project(snapshot)
        .and_then(|p| serde_json::from_str(types::text(&p.values, project::REQUIREMENTS)?).ok())
        .filter(|r: &Vec<Rule>| sound(r))
        .unwrap_or_default()
}

/// The entities the elements of a category are written as.
const fn entities(category: Category) -> &'static [&'static str] {
    match category {
        Category::Wall => &["IFCWALL", "IFCCURTAINWALL"],
        Category::Floor => &["IFCSLAB"],
        Category::Roof => &["IFCROOF"],
        Category::Ceiling => &["IFCCOVERING"],
        Category::Door => &["IFCDOOR"],
        Category::Window => &["IFCWINDOW"],
        Category::Stair => &["IFCSTAIR"],
        Category::Room => &["IFCSPACE"],
        Category::Opening => &["IFCOPENINGELEMENT"],
        Category::Railing => &["IFCRAILING"],
        Category::Ramp => &["IFCRAMP"],
        Category::Component => &[
            "IFCFURNITURE",
            "IFCSANITARYTERMINAL",
            "IFCLIGHTFIXTURE",
            "IFCELECTRICAPPLIANCE",
            "IFCUNITARYEQUIPMENT",
            "IFCBUILDINGELEMENTPROXY",
        ],
        Category::Duct => &["IFCDUCTSEGMENT", "IFCDUCTFITTING"],
        Category::Pipe => &["IFCPIPESEGMENT", "IFCPIPEFITTING"],
        Category::Electrical => &["IFCCABLECARRIERSEGMENT", "IFCCABLECARRIERFITTING"],
        Category::Column => &["IFCCOLUMN"],
        Category::Framing => &["IFCBEAM", "IFCMEMBER"],
        Category::Foundation => &["IFCFOOTING", "IFCPILE"],
        Category::Rebar => &["IFCREINFORCINGBAR", "IFCREINFORCINGMESH"],
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// One value, or a choice of several.
fn choice(tag: &str, values: &[&str]) -> String {
    match values {
        [one] => format!("<{tag}><simpleValue>{}</simpleValue></{tag}>", escaped(one)),
        many => {
            let mut out = format!("<{tag}><xs:restriction base=\"xs:string\">");
            for value in many {
                let _ = write!(out, "<xs:enumeration value=\"{}\"/>", escaped(value));
            }
            let _ = write!(out, "</xs:restriction></{tag}>");
            out
        }
    }
}

/// The rules as a file of information requirements (IDS 1.0) called `title`: a specification for
/// each rule, whose name is that of the rule.
#[must_use]
pub fn to_ids(rules: &[Rule], title: &str) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <ids xmlns=\"http://standards.buildingsmart.org/IDS\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:schemaLocation=\"http://standards.buildingsmart.org/IDS \
         http://standards.buildingsmart.org/IDS/1.0/ids.xsd\">\n  \
         <info><title>{}</title></info>\n  <specifications>\n",
        escaped(title)
    );
    for rule in rules {
        let Some(category) = category(&rule.category) else {
            continue;
        };
        let values: Vec<&str> = rule
            .value
            .split('|')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .collect();
        let value = if values.is_empty() {
            String::new()
        } else {
            choice("value", &values)
        };
        let (set, name) = (rule.set.trim(), rule.name.trim());
        let asked = match rule.kind {
            Kind::Property => format!(
                "<property cardinality=\"required\">{}{}{value}</property>",
                choice("propertySet", &[set]),
                choice("baseName", &[name]),
            ),
            Kind::Attribute => format!(
                "<attribute cardinality=\"required\">{}{value}</attribute>",
                choice("name", &[name]),
            ),
            Kind::Classification => format!(
                "<classification cardinality=\"required\">{value}{}</classification>",
                choice("system", &[set]),
            ),
            Kind::Material => format!("<material cardinality=\"required\">{value}</material>"),
        };
        let _ = write!(
            out,
            "    <specification name=\"{}\" ifcVersion=\"IFC4\">\n      \
             <applicability minOccurs=\"0\" maxOccurs=\"unbounded\"><entity>{}</entity></applicability>\n      \
             <requirements>{asked}</requirements>\n    </specification>\n",
            escaped(&rule.title()),
            choice("name", entities(category)),
        );
    }
    out.push_str("  </specifications>\n</ids>\n");
    out
}

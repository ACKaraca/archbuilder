//! `archbuilder.price_list.import` reads a list of unit prices from a workbook or a text table into
//! the price library of the project, or brings a list that is there up to date.

use std::io::Read as _;
use std::path::Path;

use arc_base::{Error, Result};
use arc_command::{CommandSpec, Context, Permission, Registry};
use arc_io_common::ReadOptions;
use archbuilder_commands::price_list as lists;
use archbuilder_model::names::{fold, same};
use archbuilder_model::price_list::{self, PriceList};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::issue::Msg;

/// The identifier of the command.
pub const PRICE_LIST_IMPORT: &str = "archbuilder.price_list.import";

/// The letters of the Turkish code page that are others in Latin-1.
const TURKISH: [(u8, char); 6] = [
    (0xD0, 'Ğ'),
    (0xDD, 'İ'),
    (0xDE, 'Ş'),
    (0xF0, 'ğ'),
    (0xFD, 'ı'),
    (0xFE, 'ş'),
];

/// Parameters of `archbuilder.price_list.import`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportPrices {
    /// The file: a workbook (`.xlsx`), or a text table (`.csv`, `.txt`) with commas, semicolons or
    /// tabs between its cells.
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The name of the list; that of the file when absent. A list of this name is brought up to
    /// date.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub name: Option<String>,
    /// Whether the work items of the bill get the prices at once.
    #[serde(default)]
    pub apply: bool,
}

/// What `archbuilder.price_list.import` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PricesRead {
    /// The name of the list.
    pub list: String,
    /// How many prices it has.
    pub prices: usize,
    /// How many of them the list did not have before.
    pub new: usize,
    /// How many have another price than before.
    pub changed: usize,
    /// How many of before are gone.
    pub gone: usize,
    /// How many work items of the bill have another price now.
    pub items: usize,
}

fn text_of(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| {
        e.as_bytes()
            .iter()
            .map(|b| {
                let turkish = TURKISH.iter().find(|(code, _)| code == b);
                turkish.map_or(char::from(*b), |(_, letter)| *letter)
            })
            .collect()
    })
}

fn import(ctx: &mut Context<'_>, p: ImportPrices) -> Result<PricesRead> {
    ctx.checkpoint()?;
    let unreadable = || Error::new(crate::error::codes::PRICE_FILE);
    let path = Path::new(&p.path);
    let limit = ctx.limits().input_bytes;
    let mut bytes = Vec::new();
    ctx.open_read(path)?
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let rows = if bytes.starts_with(b"PK") {
        let options = ReadOptions {
            limits: *ctx.limits(),
            cancel: arc_base::Cancel::new(),
        };
        crate::xlsx::first_sheet(&bytes, &options).map_err(|e| unreadable().with_source(e))?
    } else {
        price_list::cells(&text_of(bytes))
    };
    let prices = price_list::read(&rows);
    if prices.is_empty() {
        return Err(unreadable());
    }
    let stem = || Some(path.file_stem()?.to_string_lossy().into_owned());
    let name = p
        .name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .or_else(stem)
        .unwrap_or_else(|| "1".to_owned());
    let mut date = archbuilder_model::time::iso8601(ctx.now_unix_millis());
    date.truncate(10);
    let old: std::collections::BTreeMap<String, f64> = price_list::all(ctx.snapshot())
        .into_iter()
        .find(|l| same(&l.name, &name))
        .map(|l| l.prices)
        .unwrap_or_default()
        .iter()
        .map(|p| (fold(&p.code), p.price))
        .collect();
    let (mut new, mut changed) = (0, 0);
    for price in &prices {
        match old.get(&fold(&price.code)) {
            None => new += 1,
            Some(before) if (before - price.price).abs() > 1.0e-9 => changed += 1,
            Some(_) => {}
        }
    }
    let count = prices.len();
    let list = PriceList { name, date, prices };
    let name = list.name.clone();
    lists::put(ctx, list)?;
    let items = if p.apply {
        lists::use_list(ctx, &name)?.changed
    } else {
        0
    };
    Ok(PricesRead {
        list: name,
        prices: count,
        new,
        changed,
        gone: old.len() + new - count,
        items,
    })
}

/// Registers the command of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(
        CommandSpec::new(
            PRICE_LIST_IMPORT,
            Msg {
                message_id: "ab-cmd-price-list-import-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-price-list-import-description",
            }
            .message_id,
            import,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )
}

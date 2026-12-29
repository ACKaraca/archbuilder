//! `archbuilder.sheet.second_language` and `archbuilder.sheet.texts`: the second language of the
//! sheets ([`archbuilder_model::bilingual`]) and what of them it still lacks.

use std::collections::BTreeMap;

use arc_base::{Error, Result};
use arc_command::error::codes::PARAMS_INVALID;
use arc_command::{CommandSpec, Context, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, Snapshot, Value};
use archbuilder_model::bilingual::{MAX_BYTES, Second};
use archbuilder_model::spatial;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::publish::{sheet_language, sheet_texts};

/// The identifier of the command that sets the second language.
pub const SECOND_LANGUAGE: &str = "archbuilder.sheet.second_language";
/// The identifier of the query of the texts of the sheets.
pub const TEXTS: &str = "archbuilder.sheet.texts";

/// Parameters of `archbuilder.sheet.second_language`; what is absent stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SecondLanguage {
    /// The second language: `en`, `tr` or the code of another one; empty for none.
    #[schemars(length(max = 16))]
    pub language: Option<String>,
    /// Whether it stands in the place of the first language instead of beside it.
    pub alone: Option<bool>,
    /// Own translations by the text as the project has it; an empty one is taken away.
    pub words: BTreeMap<String, String>,
}

/// What `archbuilder.sheet.second_language` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Changed {
    /// Whether anything changed.
    pub changed: bool,
}

/// Parameters of `archbuilder.sheet.texts`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TextsParams {
    /// The first language of the sheets; that of the project by default.
    #[schemars(length(max = 16))]
    pub language: Option<String>,
}

/// A text of the sheets.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SheetText {
    /// The text.
    pub text: String,
    /// The sheet it is met on first.
    pub sheet: String,
    /// What the second language has for it.
    pub second: Option<String>,
}

/// What `archbuilder.sheet.texts` returns.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Texts {
    /// The texts in the order of the sheets, each once; those without a letter are left out.
    pub texts: Vec<SheetText>,
}

fn set(ctx: &mut Context<'_>, p: SecondLanguage) -> Result<Changed> {
    let old = Second::of(ctx.snapshot());
    let mut new = old.clone();
    if let Some(language) = p.language {
        language.trim().clone_into(&mut new.language);
    }
    new.alone = p.alone.unwrap_or(old.alone);
    for (text, second) in p.words {
        let (text, second) = (text.trim(), second.trim());
        if second.is_empty() {
            new.words.remove(text);
        } else {
            new.words.insert(text.to_owned(), second.to_owned());
        }
    }
    if new == old {
        return Ok(Changed { changed: false });
    }
    let json = serde_json::to_string(&new).map_err(|_| Error::new(PARAMS_INVALID))?;
    if !new.valid() || json.len() as u64 > MAX_BYTES {
        return Err(Error::new(PARAMS_INVALID));
    }
    let project = spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(PARAMS_INVALID))?;
    let value = (new != Second::default()).then_some(Value::String(json));
    ctx.txn()?
        .modify(project.id, FieldPath::new("second_language"), value)?;
    Ok(Changed { changed: true })
}

/// The texts of the sheets of `snapshot`, whose first language is `language`.
///
/// # Errors
/// When a sheet cannot be drawn.
pub fn read(snapshot: &Snapshot, language: &str) -> Result<Texts> {
    let texts = sheet_texts(snapshot, language)?
        .into_iter()
        .filter(|(text, ..)| archbuilder_model::bilingual::has_words(text))
        .map(|(text, sheet, second)| SheetText {
            text,
            sheet,
            second,
        })
        .collect();
    Ok(Texts { texts })
}

fn texts(ctx: &mut Context<'_>, p: TextsParams) -> Result<Texts> {
    let language = sheet_language(ctx, p.language);
    read(ctx.snapshot(), &language)
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        SECOND_LANGUAGE,
        Msg {
            message_id: "ab-cmd-sheet-second-language-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-sheet-second-language-description",
        }
        .message_id,
        set,
    ))?;
    registry.register(
        CommandSpec::new(
            TEXTS,
            Msg {
                message_id: "ab-cmd-sheet-texts-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-sheet-texts-description",
            }
            .message_id,
            texts,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read]),
    )
}

//! The material commands that read or write files. `archbuilder.material.set_picture` gives a
//! material a PNG or JPEG file as its texture; the document keeps the file, so it opens without
//! it.
//!
//! `export`, `import` and `paste` carry materials between projects as UTF-8 JSON
//! (`.archbmat`): `{"format": "archbuilder-materials", "version": 1, "materials": [..]}`. A
//! material is an object with the parameters of `archbuilder.material.create` and, when it has
//! one, `picture`: the PNG or JPEG file in base 64.

use std::io::Read as _;
use std::path::Path;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Permission, Registry, UndoBehavior};
use arc_doc::{FieldPath, GeometryBytes, Snapshot, Value};
use archbuilder_commands::material::{CreateMaterial, add, material_from, params_of, write};
use archbuilder_commands::transfer::Conflict;
use archbuilder_model::material::{Library, Material, field};
use archbuilder_model::names;
use archbuilder_model::texture::{MAX_FILE, Texture};
use archbuilder_model::{spatial, underlay};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};

use crate::error::codes;

/// The identifier of the command.
pub const MATERIAL_SET_PICTURE: &str = "archbuilder.material.set_picture";

/// Parameters of `archbuilder.material.set_picture`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetPicture {
    /// The material: its identifier or its name.
    #[schemars(length(min = 1, max = 256))]
    pub material: String,
    /// The picture (`.png` or `.jpg`).
    pub path: String,
}

/// The material that got a picture.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PictureSet {
    /// The material.
    pub material: IdParam,
}

fn set(ctx: &mut Context<'_>, p: SetPicture) -> Result<PictureSet> {
    let id = archbuilder_commands::material::find(ctx.snapshot(), &p.material)?;
    let file = picture_file(ctx, &p.path, MAX_FILE)?;
    let txn = ctx.txn()?;
    let picture = Value::Geometry(GeometryBytes(file));
    txn.modify(id, FieldPath::new("picture"), Some(picture))?;
    let texture = Value::Enum(Texture::Picture.code());
    txn.modify(id, FieldPath::new("texture"), Some(texture))?;
    Ok(PictureSet {
        material: IdParam(id),
    })
}

/// The bytes of a file that is a picture of at most `most` bytes.
pub(crate) fn picture_file(ctx: &Context<'_>, path: &str, most: usize) -> Result<Vec<u8>> {
    let file = crate::underlay::content(ctx, Path::new(path))?;
    if file.len() > most || underlay::pixels(&file).is_none() {
        return Err(Error::new(codes::PICTURE_UNREADABLE));
    }
    Ok(file)
}

/// The command that writes materials to a file.
pub const MATERIAL_EXPORT: &str = "archbuilder.material.export";
/// The command that takes the materials of a file.
pub const MATERIAL_IMPORT: &str = "archbuilder.material.import";
/// The command that takes the materials of a copied text.
pub const MATERIAL_PASTE: &str = "archbuilder.material.paste";

const FORMAT: &str = "archbuilder-materials";
/// The most bytes of a file of materials.
const MAX_EXCHANGE: usize = 64 << 20;
/// The most materials of one file.
const MAX_MATERIALS: usize = 2000;

/// Parameters of `archbuilder.material.export`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportMaterials {
    /// The file to write (`.archbmat`).
    pub path: String,
    /// The materials, identifiers or names; all when absent or empty.
    #[serde(default)]
    pub materials: Vec<String>,
}

/// Parameters of `archbuilder.material.import`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportMaterials {
    /// The file to read (`.archbmat`).
    pub path: String,
    /// What to do with a name the project has: `keep` (default), `overwrite` or `rename`.
    #[serde(default)]
    pub conflict: Option<String>,
}

/// Parameters of `archbuilder.material.paste`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PasteMaterials {
    /// The copied materials, as in a file.
    pub text: String,
    /// What to do with a name the project has: `keep` (default), `overwrite` or `rename`.
    #[serde(default)]
    pub conflict: Option<String>,
}

/// How many materials a file was written with.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MaterialsWritten {
    /// The materials.
    pub materials: usize,
}

/// What an import did.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct MaterialsTaken {
    /// Materials made.
    pub added: usize,
    /// Materials replaced.
    pub overwritten: usize,
    /// Names left as the project had them.
    pub kept: usize,
}

#[derive(Debug, Deserialize)]
struct Exchange {
    format: String,
    version: u32,
    materials: Vec<Map<String, Json>>,
}

fn invalid() -> Error {
    Error::new(archbuilder_commands::error::codes::MATERIAL_VALUE).with_arg("field", "file")
}

/// The materials `ids` of `snapshot` (all when empty) as the text of a file; also what copying
/// puts aside for another project.
///
/// # Errors
/// `ab.cmd.material_value` when the text would be larger than a file may be.
pub fn exchange_text(snapshot: &Snapshot, ids: &[ObjectId]) -> Result<(String, usize)> {
    let mut size = 0;
    let mut out = Vec::new();
    for (id, material) in Library::of(snapshot).iter() {
        if !ids.is_empty() && !ids.contains(&id) {
            continue;
        }
        let mut entry = params_of(material);
        let object = spatial::get(snapshot, id);
        if let Some(Some(Value::Geometry(file))) =
            object.as_ref().and_then(|o| o.values.get(field::PICTURE))
        {
            size += file.0.len() / 3 * 4;
            if size > MAX_EXCHANGE {
                return Err(invalid());
            }
            entry.insert("picture".to_owned(), json!(crate::mesh::base64(&file.0)));
        }
        out.push(entry);
    }
    let count = out.len();
    let text = json!({"format": FORMAT, "version": 1, "materials": out}).to_string();
    if count > MAX_MATERIALS || text.len() > MAX_EXCHANGE {
        return Err(invalid());
    }
    Ok((text, count))
}

/// The bytes of base 64 `text`; `None` when it is none.
fn bytes_of(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let (mut bits, mut count) = (0_u32, 0);
    for sign in text {
        let value = match sign {
            b'A'..=b'Z' => sign - b'A',
            b'a'..=b'z' => sign - b'a' + 26,
            b'0'..=b'9' => sign - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6 | u32::from(value)) & 0x00ff_ffff;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(u8::try_from(bits >> count & 0xff).ok()?);
        }
    }
    Some(out)
}

/// The materials of `text` with their pictures, every one checked.
fn read(text: &str) -> Result<Vec<(Material, Option<Vec<u8>>)>> {
    if text.len() > MAX_EXCHANGE {
        return Err(invalid());
    }
    let file: Exchange = serde_json::from_str(text).map_err(|e| invalid().with_source(e))?;
    if file.format != FORMAT || file.version != 1 || file.materials.len() > MAX_MATERIALS {
        return Err(invalid());
    }
    file.materials
        .into_iter()
        .map(|mut entry| {
            let picture = match entry.remove("picture") {
                None => None,
                Some(Json::String(text)) => {
                    let bytes = bytes_of(&text).ok_or_else(invalid)?;
                    if bytes.len() > MAX_FILE || underlay::pixels(&bytes).is_none() {
                        return Err(Error::new(codes::PICTURE_UNREADABLE));
                    }
                    Some(bytes)
                }
                Some(_) => return Err(invalid()),
            };
            let params: CreateMaterial = serde_json::from_value(Json::Object(entry))
                .map_err(|e| invalid().with_source(e))?;
            let material = material_from(&params)?;
            if material.name.is_empty() || material.name.len() > 256 {
                return Err(invalid());
            }
            Ok((material, picture))
        })
        .collect()
}

fn take(ctx: &mut Context<'_>, text: &str, conflict: Option<&str>) -> Result<MaterialsTaken> {
    let conflict = Conflict::parse(conflict.unwrap_or("keep"))?;
    let mut done = MaterialsTaken::default();
    for (mut material, picture) in read(text)? {
        let there = Library::of(ctx.snapshot());
        let existing = there.id(&material.name);
        let id = match (existing, conflict) {
            (Some(_), Conflict::Keep) => {
                done.kept += 1;
                continue;
            }
            (Some(id), Conflict::Overwrite) => {
                write(ctx, id, &material)?;
                done.overwritten += 1;
                id
            }
            (existing, _) => {
                if existing.is_some() {
                    let base = material.name.clone();
                    material.name = (2..)
                        .map(|n| format!("{base} ({n})"))
                        .find(|c| !there.iter().any(|(_, m)| names::same(&m.name, c)))
                        .unwrap_or(base);
                    material.extra.library_key.clear();
                }
                done.added += 1;
                add(ctx, &material)?
            }
        };
        let had = spatial::get(ctx.snapshot(), id)
            .is_some_and(|o| o.values.get(field::PICTURE).is_some_and(Option::is_some));
        if had || picture.is_some() {
            let picture = picture.map(|p| Value::Geometry(GeometryBytes(p)));
            ctx.txn()?.modify(id, FieldPath::new("picture"), picture)?;
        }
    }
    archbuilder_commands::structure::ensure_valid(ctx)?;
    Ok(done)
}

fn export(ctx: &mut Context<'_>, p: ExportMaterials) -> Result<MaterialsWritten> {
    let snapshot = ctx.snapshot();
    let ids = p
        .materials
        .iter()
        .map(|m| archbuilder_commands::material::find(snapshot, m))
        .collect::<Result<Vec<_>>>()?;
    let (text, materials) = exchange_text(snapshot, &ids)?;
    archbuilder_commands::export_file::write(ctx, Path::new(&p.path), text.as_bytes())?;
    Ok(MaterialsWritten { materials })
}

fn import(ctx: &mut Context<'_>, p: ImportMaterials) -> Result<MaterialsTaken> {
    let mut bytes = Vec::new();
    ctx.open_read(Path::new(&p.path))?
        .take(MAX_EXCHANGE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::new(arc_command::error::codes::PATH_IO).with_source(e))?;
    let text = String::from_utf8(bytes).map_err(|e| invalid().with_source(e))?;
    take(ctx, &text, p.conflict.as_deref())
}

fn paste(ctx: &mut Context<'_>, p: PasteMaterials) -> Result<MaterialsTaken> {
    take(ctx, &p.text, p.conflict.as_deref())
}

/// Registers the commands.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    struct Msg {
        message_id: &'static str,
    }
    registry.register(
        CommandSpec::new(
            MATERIAL_SET_PICTURE,
            Msg {
                message_id: "ab-cmd-material-set-picture-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-material-set-picture-description",
            }
            .message_id,
            set,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    registry.register(
        CommandSpec::new(
            MATERIAL_EXPORT,
            Msg {
                message_id: "ab-cmd-material-export-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-material-export-description",
            }
            .message_id,
            export,
        )
        .with_undo(UndoBehavior::NotUndoable)
        .with_permissions([Permission::Read, Permission::FileWrite]),
    )?;
    registry.register(
        CommandSpec::new(
            MATERIAL_IMPORT,
            Msg {
                message_id: "ab-cmd-material-import-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-material-import-description",
            }
            .message_id,
            import,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileRead]),
    )?;
    registry.register(CommandSpec::new(
        MATERIAL_PASTE,
        Msg {
            message_id: "ab-cmd-material-paste-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-material-paste-description",
        }
        .message_id,
        paste,
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn base_64_reads_back_every_length() {
        for length in 0..8_u8 {
            let bytes: Vec<u8> = (0..length).map(|k| k.wrapping_mul(91)).collect();
            assert_eq!(super::bytes_of(&crate::mesh::base64(&bytes)), Some(bytes));
        }
        assert_eq!(super::bytes_of("a b"), None);
    }
}

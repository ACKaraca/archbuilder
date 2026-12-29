//! Handing a project over in one go: the PDF, DWG and DXF files of the sheets, the model and the
//! schedules of a saved set ([`archbuilder_model::publish_setup`]) in one folder.
//!
//! - `archbuilder.publish_setup.save`, `archbuilder.publish_setup.delete`: the sets.
//! - `archbuilder.file.publish_package`: writes the files of a set.

use std::path::Path;

use arc_base::{Error, Limits, ObjectId, Result};
use arc_command::{CommandSpec, Context, Permission, Registry};
use arc_doc::{FieldPath, Header, Snapshot, Value};
use archbuilder_commands::export_file;
use archbuilder_commands::structure::ensure_valid;
use archbuilder_model::publish_setup::{self, PATTERN, Pdf, Setup, clean};
use archbuilder_model::{names, schedule, sheet, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::command::{ExportMeshParams, ExportParams, MeshFormatParam};
use crate::error::codes;
use crate::publish::{PublishOptions, iso_date, publish_pdf, sheet_language};
use crate::publish_dxf::{DxfOptions, PublishedDxf, Target, publish_dwg, publish_dxf};
use crate::xlsx::ExportXlsx;

/// The identifier of the command that keeps a set of files.
pub const SETUP_SAVE: &str = "archbuilder.publish_setup.save";
/// The identifier of the command that forgets a set.
pub const SETUP_DELETE: &str = "archbuilder.publish_setup.delete";
/// The identifier of the command that writes the files of a set.
pub const PUBLISH_PACKAGE: &str = "archbuilder.file.publish_package";

/// How the sheets go into PDF files.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PdfParam {
    /// No PDF file.
    None,
    /// All sheets in one file.
    #[default]
    One,
    /// A file for each sheet.
    Each,
}

/// Parameters of `archbuilder.publish_setup.save`; a set of the same name is replaced.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveSetup {
    /// The name of the set.
    #[schemars(length(min = 1, max = 200))]
    pub name: String,
    /// The sheet set that goes out; every sheet without one.
    #[serde(default)]
    pub sheets: Option<String>,
    /// The PDF files.
    #[serde(default)]
    pub pdf: PdfParam,
    /// Each sheet as DWG.
    #[serde(default)]
    pub dwg: bool,
    /// Each sheet as DXF.
    #[serde(default)]
    pub dxf: bool,
    /// All sheets in one DWG or DXF file, each a layout, instead of a file for each.
    #[serde(default)]
    pub one_drawing: bool,
    /// The model as IFC.
    #[serde(default)]
    pub ifc: bool,
    /// The model as glTF.
    #[serde(default)]
    pub model: bool,
    /// Every schedule as a workbook.
    #[serde(default)]
    pub schedules: bool,
    /// The name of a file for one sheet, with `{file}`, `{number}`, `{name}` and `{date}`.
    #[serde(default)]
    #[schemars(length(max = 200))]
    pub pattern: Option<String>,
}

/// Parameters of `archbuilder.publish_setup.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteSetup {
    /// The name of the set.
    pub name: String,
}

/// What the commands that change the sets return.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SetupsKept {
    /// The names of the sets of the project.
    pub setups: Vec<String>,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

fn keep(ctx: &mut Context<'_>, setups: &[Setup]) -> Result<SetupsKept> {
    let text = serde_json::to_string(setups)
        .ok()
        .filter(|t| publish_setup::all_sound(setups) && t.len() as u64 <= publish_setup::MAX_BYTES)
        .ok_or_else(invalid)?;
    let id = spatial::project(ctx.snapshot())
        .ok_or_else(|| Error::new(codes::NO_STRUCTURE))?
        .id;
    let value = (!setups.is_empty()).then_some(Value::String(text));
    ctx.txn()?.modify(id, FieldPath::new("publishing"), value)?;
    ensure_valid(ctx)?;
    Ok(SetupsKept {
        setups: setups.iter().map(|s| s.name.clone()).collect(),
    })
}

fn save(ctx: &mut Context<'_>, p: SaveSetup) -> Result<SetupsKept> {
    let sheets = p
        .sheets
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if let Some(name) = &sheets
        && sheet::set_of(ctx.snapshot(), name).is_none()
    {
        return Err(Error::new(codes::PUBLISH_SHEET_UNKNOWN));
    }
    let new = Setup {
        name: p.name.trim().to_owned(),
        sheets,
        pdf: match p.pdf {
            PdfParam::None => Pdf::None,
            PdfParam::One => Pdf::One,
            PdfParam::Each => Pdf::Each,
        },
        dwg: p.dwg,
        dxf: p.dxf,
        one_drawing: p.one_drawing,
        ifc: p.ifc,
        model: p.model,
        schedules: p.schedules,
        pattern: p
            .pattern
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| PATTERN.to_owned()),
    };
    let mut setups = publish_setup::setups(ctx.snapshot());
    match setups.iter_mut().find(|s| names::same(&s.name, &new.name)) {
        Some(old) => *old = new,
        None => setups.push(new),
    }
    keep(ctx, &setups)
}

fn delete(ctx: &mut Context<'_>, p: &DeleteSetup) -> Result<SetupsKept> {
    let mut setups = publish_setup::setups(ctx.snapshot());
    let before = setups.len();
    setups.retain(|s| !names::same(&s.name, p.name.trim()));
    if setups.len() == before {
        return Err(Error::new(codes::PUBLISH_SETUP_UNKNOWN));
    }
    keep(ctx, &setups)
}

/// Parameters of `archbuilder.file.publish_package`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublishPackage {
    /// The folder and the name of the whole, inside the session's write roots: the files are
    /// written beside each other in the folder, and their names begin with the name. An ending
    /// is left out.
    #[schemars(length(min = 1, max = 4095))]
    pub path: String,
    /// The name of the set; the first of the project without one.
    #[serde(default)]
    #[schemars(length(min = 1, max = 200))]
    pub setup: Option<String>,
    /// The language of the title block labels (`tr` or `en`); that of the project by default.
    #[serde(default)]
    #[schemars(length(max = 16))]
    pub language: Option<String>,
}

/// What `archbuilder.file.publish_package` returns.
#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct PublishedPackage {
    /// The names of the files written.
    pub files: Vec<String>,
    /// The bytes written.
    pub bytes: u64,
    /// The numbers of the sheets published.
    pub sheets: Vec<String>,
    /// The number of loss items of the DWG, DXF and IFC files: what they do not carry.
    pub losses: u64,
    /// Whether the PDF files open only with a password.
    pub protected: bool,
}

/// The files of a set as they are written.
struct Writer<'a> {
    path: &'a Path,
    out: PublishedPackage,
    checksum: blake3::Hasher,
}

impl Writer<'_> {
    /// A name with `ending` that no file of the set has yet.
    fn name(&self, stem: &str, ending: &str) -> String {
        let taken = |n: &String| self.out.files.iter().any(|f| names::same(f, n));
        let first = format!("{stem}.{ending}");
        if !taken(&first) {
            return first;
        }
        (2..=self.out.files.len() + 2)
            .map(|k| format!("{stem} ({k}).{ending}"))
            .find(|n| !taken(n))
            .unwrap_or(first)
    }

    fn write(
        &mut self,
        ctx: &mut Context<'_>,
        stem: &str,
        ending: &str,
        bytes: &[u8],
    ) -> Result<()> {
        ctx.checkpoint()?;
        let name = self.name(stem, ending);
        export_file::write(ctx, &self.path.with_file_name(&name), bytes)?;
        self.checksum.update(bytes);
        self.wrote(name, bytes.len());
        Ok(())
    }

    /// The DWG and the DXF file of `target` as the set asks for them, with their pictures.
    fn drawings(
        &mut self,
        ctx: &mut Context<'_>,
        setup: &Setup,
        stem: &str,
        (target, language): (Target, &str),
    ) -> Result<()> {
        type Make = fn(&Snapshot, &DxfOptions) -> Result<PublishedDxf>;
        let kinds: [(bool, &str, Make); 2] = [
            (setup.dwg, "dwg", publish_dwg),
            (setup.dxf, "dxf", publish_dxf),
        ];
        for (_, ending, make) in kinds.into_iter().filter(|k| k.0) {
            // The pictures of the two files have names of their own.
            let name = self.name(stem, ending);
            let own = name.strip_suffix(&format!(".{ending}")).unwrap_or(stem);
            let options = DxfOptions {
                target: target.clone(),
                language: language.to_owned(),
                pictures: Some(format!("{own}-{ending}")),
            };
            let made = make(ctx.snapshot(), &options)?;
            self.out.losses += made.report.items.len() as u64;
            self.write(ctx, stem, ending, &made.bytes)?;
            for (name, bytes) in &made.pictures {
                let stem = name.strip_suffix(".png").unwrap_or(name);
                self.write(ctx, stem, "png", bytes)?;
            }
        }
        Ok(())
    }

    fn wrote(&mut self, name: String, bytes: usize) {
        self.out.files.push(name);
        self.out.bytes += bytes as u64;
    }

    fn at(&self, name: &str) -> String {
        self.path
            .with_file_name(name)
            .to_string_lossy()
            .into_owned()
    }
}

/// The sheets of a set with their numbers and names.
fn sheets_of(ctx: &Context<'_>, setup: &Setup) -> Result<Vec<(ObjectId, String, String)>> {
    let snapshot = ctx.snapshot();
    let ids = match &setup.sheets {
        Some(name) => {
            sheet::set_of(snapshot, name)
                .ok_or_else(|| Error::new(codes::PUBLISH_SHEET_UNKNOWN))?
                .1
        }
        None => sheet::sheets(snapshot).iter().map(|s| s.id).collect(),
    };
    Ok(ids
        .into_iter()
        .filter_map(|id| {
            let paper = sheet::Sheet::from_values(&spatial::get(snapshot, id)?.values)?;
            Some((id, paper.number, paper.name))
        })
        .collect())
}

fn publish(ctx: &mut Context<'_>, p: PublishPackage) -> Result<PublishedPackage> {
    ctx.checkpoint()?;
    let password = crate::pdf_lock::take();
    let setup = match &p.setup {
        Some(name) => publish_setup::find(ctx.snapshot(), name),
        None => publish_setup::setups(ctx.snapshot()).into_iter().next(),
    };
    let setup = setup.ok_or_else(|| Error::new(codes::PUBLISH_SETUP_UNKNOWN))?;
    let path = Path::new(&p.path);
    let stem = clean(
        path.file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or_default(),
    );
    let language = sheet_language(ctx, p.language);
    let date = iso_date(ctx.now_unix_millis());
    let drawn = setup.draws() || setup.pdf != Pdf::None;
    let sheets = if drawn {
        sheets_of(ctx, &setup)?
    } else {
        Vec::new()
    };
    if drawn && sheets.is_empty() {
        return Err(Error::new(codes::PUBLISH_NO_SHEETS));
    }
    let mut w = Writer {
        path,
        out: PublishedPackage {
            protected: password.is_some() && setup.pdf != Pdf::None,
            ..PublishedPackage::default()
        },
        checksum: blake3::Hasher::new(),
    };
    let pdf = PdfMaker {
        language: language.clone(),
        limits: *ctx.limits(),
        password,
    };
    if setup.pdf == Pdf::One {
        let bytes = pdf.make(ctx, sheets.iter().map(|s| s.0).collect())?;
        w.write(ctx, &stem, "pdf", &bytes)?;
    }
    if setup.one_drawing {
        let ids = sheets.iter().map(|s| s.0).collect();
        w.drawings(ctx, &setup, &stem, (Target::Sheets(ids), &language))?;
    }
    for (id, number, name) in &sheets {
        let file = setup.file_of(&stem, (number, name), &date);
        if setup.pdf == Pdf::Each {
            let bytes = pdf.make(ctx, vec![*id])?;
            w.write(ctx, &file, "pdf", &bytes)?;
        }
        if !setup.one_drawing {
            w.drawings(ctx, &setup, &file, (Target::Sheet(*id), &language))?;
        }
    }
    w.out.sheets = sheets.into_iter().map(|s| s.1).collect();
    whole(ctx, &setup, &stem, &mut w)?;
    record(ctx, &w, &stem, date)?;
    Ok(w.out)
}

struct PdfMaker {
    language: String,
    limits: Limits,
    password: Option<String>,
}

impl PdfMaker {
    fn make(&self, ctx: &Context<'_>, sheets: Vec<ObjectId>) -> Result<Vec<u8>> {
        let options = PublishOptions {
            sheets: Some(sheets),
            language: self.language.clone(),
            limits: self.limits,
        };
        let bytes = publish_pdf(ctx.snapshot(), &options)?.bytes;
        match &self.password {
            Some(password) => crate::pdf_lock::lock(&bytes, password),
            None => Ok(bytes),
        }
    }
}

/// The files that hold the whole model: IFC, glTF and the schedules.
fn whole(ctx: &mut Context<'_>, setup: &Setup, stem: &str, w: &mut Writer<'_>) -> Result<()> {
    if setup.ifc {
        let name = w.name(stem, "ifc");
        let made = crate::command::export(
            ctx,
            ExportParams {
                path: w.at(&name),
                schema: None,
            },
        )?;
        w.out.losses += made.dropped + made.approximated;
        w.wrote(name, usize::try_from(made.bytes).unwrap_or(usize::MAX));
    }
    if setup.model {
        let name = w.name(stem, "glb");
        let made = crate::command::export_mesh_command(
            ctx,
            ExportMeshParams {
                path: w.at(&name),
                format: Some(MeshFormatParam::Glb),
                unit: None,
                selection: false,
                elements: Vec::new(),
                hidden: Vec::new(),
                merge: false,
                materials: true,
            },
        )?;
        w.wrote(name, usize::try_from(made.bytes).unwrap_or(usize::MAX));
    }
    if setup.schedules {
        let schedules: Vec<(ObjectId, String)> = schedule::all(ctx.snapshot())
            .into_iter()
            .map(|s| (s.id, s.name))
            .collect();
        for (id, title) in schedules {
            let name = w.name(&clean(&format!("{stem}-{title}")), "xlsx");
            let made = crate::xlsx::export(
                ctx,
                ExportXlsx {
                    schedule: id.to_string(),
                    path: w.at(&name),
                },
            )?;
            w.wrote(name, made.bytes);
        }
    }
    Ok(())
}

/// One publication for the whole set.
fn record(ctx: &mut Context<'_>, w: &Writer<'_>, stem: &str, date: String) -> Result<()> {
    let project =
        spatial::project(ctx.snapshot()).ok_or_else(|| Error::new(codes::NO_STRUCTURE))?;
    let id: ObjectId = ctx.new_id();
    let record = sheet::Publication {
        file: stem.to_owned(),
        revision: ctx.txn()?.base().revision(),
        date,
        sheets: w.out.sheets.clone(),
        checksum: w.checksum.finalize().to_hex().to_string(),
    };
    let header = Header {
        owner: Some(project.id),
        ..Header::default()
    };
    ctx.txn()?
        .create(types::PUBLICATION, id, header, record.values())?;
    Ok(())
}

struct Message {
    message_id: &'static str,
}

/// Registers the commands of this module. Publishing writes the files and records one
/// publication in an undoable transaction (the files stay when the record is undone).
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        SETUP_SAVE,
        Message {
            message_id: "ab-io-command-setup-save-label",
        }
        .message_id,
        Message {
            message_id: "ab-io-command-setup-save-description",
        }
        .message_id,
        save,
    ))?;
    registry.register(CommandSpec::new(
        SETUP_DELETE,
        Message {
            message_id: "ab-io-command-setup-delete-label",
        }
        .message_id,
        Message {
            message_id: "ab-io-command-setup-delete-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: DeleteSetup| delete(ctx, &p),
    ))?;
    registry.register(
        CommandSpec::new(
            PUBLISH_PACKAGE,
            Message {
                message_id: "ab-io-command-publish-package-label",
            }
            .message_id,
            Message {
                message_id: "ab-io-command-publish-package-description",
            }
            .message_id,
            publish,
        )
        .with_permissions([Permission::Read, Permission::Edit, Permission::FileWrite]),
    )
}

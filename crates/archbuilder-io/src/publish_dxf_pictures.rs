//! The pictures of a DXF or DWG publication: `IMAGE` entities, the objects they need, and the PNG
//! files beside the drawing that hold the pixels.

use std::sync::Arc;

use arc_base::Result;
use arc_base::bitmap::Bitmap;
use arc_base::math::Vector2;
use arc_draft::image::{Adjust, Placed};
use arc_io_dxf::model::{Class, Dictionary, DictionaryEntry, Image};
use arc_io_dxf::{Entity, EntityKind, Group, Handle, Object, ObjectKind, PreservedRecord};

use crate::publish_dxf::Handles;

/// The display flags of an image: shown, also when turned, with its clip and its clear pixels.
const DISPLAY: i16 = 1 | 2 | 4 | 8;

struct Picture {
    pixels: Arc<Bitmap>,
    adjust: Adjust,
    opacity: f64,
}

/// The pictures of a drawing as they are found.
pub(crate) struct Pictures {
    /// What the names of the files begin with; without it there are no pictures.
    stem: Option<String>,
    found: Vec<Picture>,
}

impl Pictures {
    pub(crate) const fn new(stem: Option<String>) -> Self {
        Self {
            stem,
            found: Vec::new(),
        }
    }

    fn name(&self, at: usize) -> String {
        let stem = self.stem.as_deref().unwrap_or_default();
        format!("{stem}-{}.png", at + 1)
    }

    /// The entity that shows `pixels` as `image` says. Its definition is the number of the picture
    /// until [`picture_objects`] gives it a handle. `None` when pictures are left out.
    pub(crate) fn place(
        &mut self,
        image: &Placed,
        opacity: f64,
        pixels: &Arc<Bitmap>,
    ) -> Option<Image> {
        self.stem.as_ref()?;
        let same = |p: &Picture| {
            Arc::ptr_eq(&p.pixels, pixels)
                && p.adjust == image.adjust
                && p.opacity.to_bits() == opacity.to_bits()
        };
        let at = self.found.iter().position(same).unwrap_or_else(|| {
            self.found.push(Picture {
                pixels: Arc::clone(pixels),
                adjust: image.adjust,
                opacity,
            });
            self.found.len() - 1
        });
        let size = [f64::from(pixels.width()), f64::from(pixels.height())];
        let whole = image.is_whole();
        let clip = if whole {
            vec![[-0.5, -0.5], [size[0] - 0.5, size[1] - 0.5]]
        } else {
            let around = image.boundary.vertices();
            around
                .iter()
                .chain(around.first())
                .map(|v| {
                    let [x, y] = image.unit(v.point);
                    [x * size[0] - 0.5, (1.0 - y) * size[1] - 0.5]
                })
                .collect()
        };
        let pixel = |v: Vector2, n: f64| [v.x / n, v.y / n, 0.0];
        Some(Image {
            class_version: Some(0),
            insert: [image.position.x, image.position.y, 0.0],
            u_vector: pixel(image.width, size[0]),
            v_vector: pixel(image.height, size[1]),
            size,
            definition: Some(Handle(at as u64)),
            display: Some(DISPLAY),
            clipping: Some(i16::from(!whole)),
            brightness: Some(50),
            contrast: Some(50),
            fade: Some(0),
            clip_type: Some(if whole { 1 } else { 2 }),
            clip_vertices: clip,
            ..Image::default()
        })
    }

    /// The files of the pictures: their names and PNG bytes.
    pub(crate) fn files(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let file = |(at, p): (usize, &Picture)| {
            // What a program does with brightness and fade differs, so the file has them applied.
            let shown = p.adjust.apply(&p.pixels, p.opacity);
            let bytes = crate::picture::png(shown.rgba(), shown.width(), shown.height())?;
            Ok((self.name(at), bytes))
        };
        self.found.iter().enumerate().map(file).collect()
    }
}

fn record(kind: &str, handle: Handle, owner: Handle, body: Vec<Group>) -> Object {
    let mut groups = vec![
        Group::text(5, handle.to_hex()),
        Group::text(330, owner.to_hex()),
    ];
    groups.extend(body);
    Object::new(ObjectKind::Preserved(PreservedRecord {
        kind: kind.to_owned(),
        groups,
    }))
}

/// Gives the pictures among `entities` their handles, adds the objects they refer to to `objects`,
/// whose first is the root dictionary, and returns the classes of those objects.
pub(crate) fn picture_objects<'a>(
    h: &mut Handles,
    pictures: &Pictures,
    entities: impl Iterator<Item = &'a mut Entity>,
    objects: &mut Vec<Object>,
) -> Vec<Class> {
    if pictures.found.is_empty() {
        return Vec::new();
    }
    let root = Handle(0x10);
    let (list, variables) = (h.next(), h.next());
    let definitions: Vec<Handle> = pictures.found.iter().map(|_| h.next()).collect();
    let mut records = Vec::new();
    let mut users = vec![Vec::new(); definitions.len()];
    for entity in entities {
        let EntityKind::Image(image) = &mut entity.kind else {
            continue;
        };
        let at = image.definition.map_or(0, |d| d.0);
        let at = usize::try_from(at).unwrap_or_default();
        let (own, reactor) = (h.next(), h.next());
        entity.head.handle = Some(own);
        image.definition = definitions.get(at).copied();
        image.reactor = Some(reactor);
        if let Some(users) = users.get_mut(at) {
            users.push(reactor);
        }
        let body = vec![
            Group::text(100, "AcDbRasterImageDefReactor"),
            Group::int(90, 2),
            Group::text(330, own.to_hex()),
        ];
        records.push(record("IMAGEDEF_REACTOR", reactor, own, body));
    }
    let entry = |name: String, handle: Handle| DictionaryEntry {
        name,
        handle,
        hard_owner: true,
    };
    let mut entries = Vec::new();
    for (at, ((picture, handle), users)) in pictures
        .found
        .iter()
        .zip(&definitions)
        .zip(users)
        .enumerate()
    {
        let file = pictures.name(at);
        entries.push(entry(
            file.strip_suffix(".png").unwrap_or(&file).to_owned(),
            *handle,
        ));
        let mut groups = vec![
            Group::text(5, handle.to_hex()),
            Group::text(102, "{ACAD_REACTORS"),
            Group::text(330, list.to_hex()),
        ];
        groups.extend(users.iter().map(|r| Group::text(330, r.to_hex())));
        groups.extend([
            Group::text(102, "}"),
            Group::text(330, list.to_hex()),
            Group::text(100, "AcDbRasterImageDef"),
            Group::int(90, 0),
            Group::text(1, file),
            Group::double(10, f64::from(picture.pixels.width())),
            Group::double(20, f64::from(picture.pixels.height())),
            Group::double(11, 1.0),
            Group::double(21, 1.0),
            Group::int(280, 1),
            Group::int(281, 0),
        ]);
        records.push(Object::new(ObjectKind::Preserved(PreservedRecord {
            kind: "IMAGEDEF".to_owned(),
            groups,
        })));
    }
    // No frames around the pictures.
    let settings = vec![
        Group::text(100, "AcDbRasterVariables"),
        Group::int(90, 0),
        Group::int(70, 0),
        Group::int(71, 1),
        Group::int(72, 0),
    ];
    records.push(record("RASTERVARIABLES", variables, root, settings));
    if let Some(Object {
        kind: ObjectKind::Dictionary(d),
        ..
    }) = objects.first_mut()
    {
        d.entries.push(entry("ACAD_IMAGE_DICT".to_owned(), list));
        d.entries
            .push(entry("ACAD_IMAGE_VARS".to_owned(), variables));
    }
    let mut dictionary = Object::new(ObjectKind::Dictionary(Dictionary {
        cloning: Some(1),
        entries,
        ..Dictionary::default()
    }));
    dictionary.head.handle = Some(list);
    dictionary.head.owner = Some(root);
    objects.push(dictionary);
    objects.extend(records);
    classes()
}

/// The class records a reader needs for the types of this module.
fn classes() -> Vec<Class> {
    [
        ("IMAGE", "AcDbRasterImage", 127, true),
        ("IMAGEDEF", "AcDbRasterImageDef", 0, false),
        ("IMAGEDEF_REACTOR", "AcDbRasterImageDefReactor", 1, false),
        ("RASTERVARIABLES", "AcDbRasterVariables", 0, false),
    ]
    .into_iter()
    .map(|(record, class, flags, entity)| Class {
        dxf_name: record.to_owned(),
        class_name: class.to_owned(),
        application: "ISM".to_owned(),
        proxy_flags: flags,
        instance_count: Some(0),
        was_proxy: 0,
        is_entity: i16::from(entity),
        ..Class::default()
    })
    .collect()
}

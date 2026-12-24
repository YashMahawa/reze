//! Regenerate the seven static faces in a staging directory for review.
use anyhow::{ensure, Context, Result};
use read_fonts::{types::Tag, FontRef};
use sigilbuzz_subset::{instance_user, AxisLimit, UserInstanceInput};
use std::{collections::BTreeMap, fs, path::PathBuf};

fn names(face: &ttf_parser::Face<'_>, family: &str, style: &str) -> Vec<u8> {
    let mut values = BTreeMap::new();
    // Preserve copyright, designer, version and OFL records.
    for name in face.names() {
        if let Some(text) = name.to_string() {
            values.entry(name.name_id).or_insert(text);
        }
    }
    let ribbi = matches!(style, "Regular" | "Bold");
    let postscript = format!("{}-{style}", family.replace(' ', ""));
    values.extend([
        (
            1,
            if ribbi {
                family.into()
            } else {
                format!("{family} {style}")
            },
        ),
        (2, if ribbi { style } else { "Regular" }.into()),
        (3, format!("{postscript};static")),
        (4, format!("{family} {style}")),
        (6, postscript),
        (16, family.into()),
        (17, style.into()),
    ]);
    let count = values.len() as u16;
    let mut table: Vec<_> = [0, count, 6 + 12 * count]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut strings = Vec::new();
    for (id, text) in values {
        let data: Vec<_> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        table.extend(
            [3, 1, 0x409, id, data.len() as u16, strings.len() as u16]
                .into_iter()
                .flat_map(u16::to_be_bytes),
        );
        strings.extend(data);
    }
    table.extend(strings);
    table
}

fn main() -> Result<()> {
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("Pass an output directory")?,
    );
    fs::create_dir_all(&out)?;
    let fonts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reze-core/fonts");
    for family in ["Manrope", "JetBrains Mono"] {
        let stem = family.replace(' ', "");
        let bytes = fs::read(fonts.join(format!("{stem}.ttf")))?;
        let source =
            sigilbuzz::Face::parse_bytes(&bytes, 0).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        for (weight, style) in [
            (400u16, "Regular"),
            (500, "Medium"),
            (600, "SemiBold"),
            (700, "Bold"),
            (800, "ExtraBold"),
        ] {
            if family != "Manrope" && !matches!(weight, 400 | 700) {
                continue;
            }
            let input = UserInstanceInput::new().with_axis(*b"wght", AxisLimit::Pin(weight.into()));
            let instance = instance_user(&source, &input).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            ensure!(
                instance.warnings.is_empty(),
                "{stem} {style}: {:?}",
                instance.warnings
            );
            let face = ttf_parser::Face::parse(&instance.bytes, 0)?;
            let mut os = face
                .raw_face()
                .table(ttf_parser::Tag::from_bytes(b"OS/2"))
                .context("OS/2")?
                .to_vec();
            let mut head = face
                .raw_face()
                .table(ttf_parser::Tag::from_bytes(b"head"))
                .context("head")?
                .to_vec();
            os[4..6].copy_from_slice(&weight.to_be_bytes());
            os[63] = (os[63] & !0x61)
                | match weight {
                    400 => 64,
                    700 => 32,
                    _ => 0,
                };
            head[45] = (head[45] & !3) | u8::from(weight == 700);
            let built = write_fonts::FontBuilder::new()
                .add_raw(Tag::new(b"name"), names(&face, family, style))
                .add_raw(Tag::new(b"OS/2"), os)
                .add_raw(Tag::new(b"head"), head)
                .copy_missing_tables(FontRef::new(&instance.bytes)?)
                .build();
            let check = ttf_parser::Face::parse(&built, 0)?;
            ensure!(!check.is_variable() && check.weight().to_number() == weight);
            ensure!(check.number_of_glyphs() == face.number_of_glyphs());
            fs::write(out.join(format!("{stem}-{style}.ttf")), built)?;
        }
    }
    Ok(())
}

//! Make slanted ("Italic") faces of the checked-in static Manrope weights,
//! for review in a staging directory. Manrope has no italic, and GPUI's
//! macOS text system draws a missing italic upright, where GTK (Pango) and
//! GPUI on Linux lean the regular face. Leaning it here, the same 0.2 shear
//! (about 11.3°), draws *emphasis* alike everywhere.
use anyhow::{ensure, Context, Result};
use std::{collections::BTreeMap, fs, path::PathBuf};
use read_fonts::{
    tables::glyf::Glyph as ReadGlyph,
    types::{Fixed, GlyphId, Tag},
    FontRef, TableProvider,
};
use write_fonts::{
    from_obj::ToOwnedTable,
    tables::{
        glyf::{Anchor, Bbox, Component, CompositeGlyph, Contour, GlyfLocaBuilder, Glyph, SimpleGlyph},
        head::MacStyle,
        hmtx::{Hmtx, LongMetric},
        os2::SelectionFlags,
    },
    from_obj::FromTableRef,
    FontBuilder,
};

/// Horizontal shift per unit of height.
const SHEAR: f64 = 0.2;

fn lean(x: i16, y: i16) -> i16 {
    (f64::from(x) + SHEAR * f64::from(y)).round() as i16
}

/// The box of a leaned box: the top shifts right, the bottom left.
fn lean_box(bbox: Bbox) -> Bbox {
    let shifts = [SHEAR * f64::from(bbox.y_min), SHEAR * f64::from(bbox.y_max)];
    Bbox {
        x_min: (f64::from(bbox.x_min) + shifts[0].min(shifts[1])).floor() as i16,
        x_max: (f64::from(bbox.x_max) + shifts[0].max(shifts[1])).ceil() as i16,
        y_min: bbox.y_min,
        y_max: bbox.y_max,
    }
}

fn names(font: &FontRef<'_>, family: &str, style: &str) -> Result<Vec<u8>> {
    let face = ttf_parser::Face::parse(font.data().as_bytes(), 0)?;
    let mut values = BTreeMap::new();
    // Keep copyright, designer, version and licence records.
    for name in face.names() {
        if let Some(text) = name.to_string() {
            values.entry(name.name_id).or_insert(text);
        }
    }
    let ribbi = matches!(style, "Italic" | "Bold Italic");
    let postscript = format!("{family}-{}", style.replace(' ', ""));
    let typographic = style.to_owned();
    values.extend([
        (1, if ribbi { family.into() } else { format!("{family} {}", style.trim_end_matches(" Italic")) }),
        (2, if ribbi { style.into() } else { "Italic".into() }),
        (3, format!("{postscript};oblique")),
        (4, format!("{family} {style}")),
        (6, postscript),
        (16, family.into()),
        (17, typographic),
    ]);
    let count = values.len() as u16;
    let mut table: Vec<_> = [0, count, 6 + 12 * count].into_iter().flat_map(u16::to_be_bytes).collect();
    let mut strings = Vec::new();
    for (id, text) in values {
        let data: Vec<_> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        table.extend([3, 1, 0x409, id, data.len() as u16, strings.len() as u16].into_iter().flat_map(u16::to_be_bytes));
        strings.extend(data);
    }
    table.extend(strings);
    Ok(table)
}

fn oblique(bytes: &[u8], family: &str, style: &str) -> Result<Vec<u8>> {
    let font = FontRef::new(bytes)?;
    let glyf = font.glyf()?;
    let loca = font.loca(None)?;
    let count = font.maxp()?.num_glyphs();
    let mut builder = GlyfLocaBuilder::new();
    let mut lsb = Vec::with_capacity(count as usize);
    for id in 0..count {
        let glyph = match loca.get_glyf(GlyphId::new(id.into()), &glyf)? {
            None => Glyph::Empty,
            Some(ReadGlyph::Simple(simple)) => {
                let mut owned = SimpleGlyph::from_table_ref(&simple);
                owned.contours = owned
                    .contours
                    .into_iter()
                    .map(|contour| {
                        let mut points: Vec<_> = contour.into();
                        for point in &mut points {
                            point.x = lean(point.x, point.y);
                        }
                        Contour::from(points)
                    })
                    .collect();
                // Hinting was for the upright outline.
                owned.instructions.clear();
                owned.recompute_bounding_box();
                Glyph::Simple(owned)
            }
            Some(ReadGlyph::Composite(composite)) => {
                let owned = CompositeGlyph::from_table_ref(&composite);
                let bbox = lean_box(owned.bbox);
                let parts = owned.components().iter().map(|part| {
                    let anchor = match part.anchor {
                        Anchor::Offset { x, y } => Anchor::Offset { x: lean(x, y), y },
                        other => other,
                    };
                    (Component::new(part.glyph, anchor, part.transform, part.flags), bbox)
                });
                Glyph::Composite(CompositeGlyph::try_from_iter(parts).map_err(|_| anyhow::anyhow!("glyph {id} has no components"))?)
            }
        };
        lsb.push(match &glyph {
            Glyph::Empty => None,
            Glyph::Simple(simple) => Some(simple.bbox.x_min),
            Glyph::Composite(composite) => Some(composite.bbox.x_min),
        });
        builder.add_glyph(&glyph)?;
    }
    let (glyf, loca, format) = builder.build();

    let mut head: write_fonts::tables::head::Head = font.head()?.to_owned_table();
    head.index_to_loc_format = format as i16;
    head.mac_style |= MacStyle::ITALIC;
    let mut hhea: write_fonts::tables::hhea::Hhea = font.hhea()?.to_owned_table();
    hhea.caret_slope_rise = 1000;
    hhea.caret_slope_run = (1000.0 * SHEAR) as i16;
    let mut post: write_fonts::tables::post::Post = font.post()?.to_owned_table();
    post.italic_angle = Fixed::from_f64(-SHEAR.atan().to_degrees());
    let mut os2: write_fonts::tables::os2::Os2 = font.os2()?.to_owned_table();
    os2.fs_selection = (os2.fs_selection - SelectionFlags::REGULAR) | SelectionFlags::ITALIC;

    // Each side bearing follows its glyph's new left edge.
    let metrics = font.hmtx()?;
    let advances: Vec<u16> = (0..count).map(|id| metrics.advance(GlyphId::new(id.into())).unwrap_or(0)).collect();
    let bearings: Vec<i16> = (0..count).map(|id| metrics.side_bearing(GlyphId::new(id.into())).unwrap_or(0)).collect();
    let long = font.hhea()?.number_of_h_metrics() as usize;
    let side = |index: usize| lsb[index].unwrap_or(bearings[index]);
    let hmtx = Hmtx::new(
        (0..long).map(|index| LongMetric::new(advances[index], side(index))).collect(),
        (long..count as usize).map(side).collect(),
    );

    let built = FontBuilder::new()
        .add_table(&glyf)?
        .add_table(&loca)?
        .add_table(&head)?
        .add_table(&hhea)?
        .add_table(&post)?
        .add_table(&os2)?
        .add_table(&hmtx)?
        .add_raw(Tag::new(b"name"), names(&font, family, style)?)
        .copy_missing_tables(font)
        .build();
    let check = ttf_parser::Face::parse(&built, 0)?;
    ensure!(check.is_italic() && check.number_of_glyphs() == count);
    Ok(built)
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args_os().nth(1).context("Pass an output directory")?);
    fs::create_dir_all(&out)?;
    let fonts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fonts");
    for (weight, style) in [("Regular", "Italic"), ("Medium", "Medium Italic"), ("SemiBold", "SemiBold Italic"), ("Bold", "Bold Italic"), ("ExtraBold", "ExtraBold Italic")] {
        let bytes = fs::read(fonts.join(format!("Manrope-{weight}.ttf")))?;
        let built = oblique(&bytes, "Manrope", style)?;
        fs::write(out.join(format!("Manrope-{}.ttf", style.replace(' ', ""))), built)?;
    }
    // Code comments are italic (GTK's highlighting); the bundled static
    // JetBrains Mono has no italic face, so lean its Regular the same way.
    let bytes = fs::read(fonts.join("JetBrainsMono-Regular.ttf"))?;
    fs::write(out.join("JetBrainsMono-Italic.ttf"), oblique(&bytes, "JetBrains Mono", "Italic")?)?;
    Ok(())
}

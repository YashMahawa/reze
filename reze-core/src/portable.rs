//! Portable SMD packing and format re-exports for the core CLI.
use anyhow::{bail, Context, Result};
use std::{collections::BTreeMap, path::Path};

pub use reze_portable::*;

/// Offline CLI packing: every picture the note shows (Markdown and reference
/// images, `![[embeds]]`, HTML `<img>`, step decks of every kind) is embedded
/// and its target pointed at the asset; the rest of the note is kept byte for
/// byte. `load` returns a picture's `data:` URL.
pub fn pack(markdown: &str, mut load: impl FnMut(&str) -> Result<String>) -> Result<PortableDocument> {
    pack_into(markdown, BTreeMap::new(), |source| load(source).map(Some))
}

/// `pack` for a note that already holds `assets` (a portable note): those
/// stay, under their names, and a picture naming one is left as written.
/// Other pictures are loaded; `load` returning `None` leaves that picture's
/// link as written (a missing file, a web picture not fetched).
pub fn pack_into(
    markdown: &str,
    mut assets: BTreeMap<String, String>,
    mut load: impl FnMut(&str) -> Result<Option<String>>,
) -> Result<PortableDocument> {
    let mut shared = BTreeMap::<String, String>::new();
    let mut next = 0usize;
    let content = reze_document::images::rewrite_images(markdown, |image| -> Result<Option<String>> {
        let source = image.target.as_str();
        if assets.contains_key(source) { return Ok(None); }
        if let Some(name) = shared.get(source) { return Ok(Some(name.clone())); }
        let data = if source.starts_with("data:") { source.to_owned() } else {
            match load(source)? { Some(data) => data, None => return Ok(None) }
        };
        let (mime, _) = image_bytes(&data)?;
        let extension = match mime { "image/svg+xml" => "svg", "image/jpeg" => "jpg", _ => mime.trim_start_matches("image/") };
        // A picture already linked as `assets/<file>` keeps its name, so the
        // note reads the same; anything else is numbered.
        let kept = source.strip_prefix("./").unwrap_or(source);
        let kept = percent_encoding::percent_decode_str(kept).decode_utf8().map(|name| name.into_owned()).unwrap_or_default();
        let name = if new_asset_name(&kept) && asset_mime(&kept) == Some(mime) && !assets.contains_key(&kept) { kept } else {
            loop {
                next += 1;
                let name = format!("assets/image-{next}.{extension}");
                if !assets.contains_key(&name) { break name; }
            }
        };
        if !new_asset_name(&name) { bail!("Unsafe FMD asset name: {name}"); }
        assets.insert(name.clone(), data); shared.insert(source.to_owned(), name.clone());
        Ok(Some(name))
    })?;
    let bundle = PortableDocument::new(content, assets); bundle.validate()?; Ok(bundle)
}

/// A picture beside a note (`root` is the note's folder) as a `data:` URL,
/// for packing: relative to the note, inside its folder, `?query` and
/// `#fragment` ignored, percent escapes decoded. Web pictures, protocol-
/// relative `//host/…` ones included, are refused: the apps download them.
pub fn local_image(root: &Path, source: &str) -> Result<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if source.contains("://") || source.starts_with("//") || source.starts_with("\\\\") {
        bail!("Remote image requires explicit download in the app: {source}");
    }
    let local = source.split(['?', '#']).next().unwrap_or(source);
    let decoded = percent_encoding::percent_decode_str(local).decode_utf8()?;
    let file = root.join(decoded.as_ref()).canonicalize().with_context(|| format!("Image is unavailable: {source}"))?;
    let root = root.canonicalize()?;
    if !file.starts_with(&root) { bail!("Image is outside the note folder: {source}"); }
    let meta = std::fs::metadata(&file)?;
    if !meta.is_file() { bail!("Image is not a file: {source}"); }
    if meta.len() > MAX_IMAGE as u64 { bail!("Image exceeds 25 MB: {source}"); }
    let mime = asset_mime(file.to_str().context("Invalid image path")?).with_context(|| format!("Unsupported image type: {source}"))?;
    let data = format!("data:{mime};base64,{}", STANDARD.encode(std::fs::read(&file)?));
    image_bytes(&data)?;
    Ok(data)
}

/// Write a portable note's pictures into `folder` (each `assets/…` name a
/// file under it), for saving the note as Markdown there. A file already
/// holding the same bytes is kept; one with other bytes, or a link, stops
/// the write and the pictures written so far are removed.
pub fn write_assets(folder: &Path, assets: &BTreeMap<String, String>) -> Result<Vec<std::path::PathBuf>> {
    let mut written = Vec::new();
    let result = (|| -> Result<()> {
        for (name, data) in assets {
            if !asset_name(name) { bail!("Unsafe portable asset name: {name}"); }
            let (_, bytes) = image_bytes(data)?;
            // An SVG becomes a file a browser can open: keep it inert.
            let bytes = if asset_mime(name) == Some("image/svg+xml") {
                inert_svg_bytes(&bytes).with_context(|| format!("This SVG is not a self-contained image: {name}"))?
            } else {
                bytes
            };
            let path = folder.join(name);
            let parent = path.parent().context("No assets folder")?;
            match std::fs::symlink_metadata(parent) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => bail!("The assets path must be a folder: {}", parent.display()),
                Err(_) => std::fs::create_dir_all(parent)?,
            }
            match std::fs::symlink_metadata(&path) {
                Ok(meta) => {
                    if !meta.is_file() || std::fs::read(&path)? != bytes {
                        bail!("An image with different contents already exists at {}", path.display());
                    }
                }
                Err(_) => {
                    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
                    written.push(path.clone());
                    std::io::Write::write_all(&mut file, &bytes)?;
                    file.sync_all()?;
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in written { let _ = std::fs::remove_file(path); }
        return Err(error);
    }
    Ok(written)
}
#[cfg(test)] mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};
    #[test] fn packs_images_written_inside_markdown_step_decks() {
        let svg = format!("data:image/svg+xml;base64,{}", STANDARD.encode(b"<svg xmlns='http://www.w3.org/2000/svg'/>"));
        let doc = pack("![a](a.svg)\n\n````reze-steps\n## One\n\n![b](b.svg)\n````\n", |_| Ok(svg.clone())).unwrap();
        assert_eq!(doc.markdown, "![a](assets/image-1.svg)\n\n````reze-steps\n## One\n\n![b](assets/image-2.svg)\n````\n");
        assert_eq!(doc.assets.len(), 2);
    }
    #[test] fn packs_wikilink_html_and_every_step_deck_picture() {
        let svg = format!("data:image/svg+xml;base64,{}", STANDARD.encode(b"<svg xmlns='http://www.w3.org/2000/svg'/>"));
        let note = "![[w.svg|30]] <img src=\"h.svg\">\n\n```reze-step-grid\n## A\n![g](g.svg)\n```\n\n```reze-steps\n{\"title\":\"J\",\"steps\":[{\"label\":\"A\",\"image\":\"j.svg\"},{\"label\":\"B\",\"markdown\":\"![m](m.svg)\"}]}\n```\n\n> ```reze-steps\n> ## Q\n> ![q](q.svg)\n> ```\n";
        let mut loaded = Vec::new();
        let doc = pack(note, |source| { loaded.push(source.to_owned()); Ok(svg.clone()) }).unwrap();
        assert_eq!(loaded, ["w.svg", "h.svg", "g.svg", "j.svg", "m.svg", "q.svg"]);
        assert_eq!(doc.assets.len(), 6);
        assert_eq!(doc.markdown, "![[assets/image-1.svg|30]] <img src=\"assets/image-2.svg\">\n\n```reze-step-grid\n## A\n![g](assets/image-3.svg)\n```\n\n```reze-steps\n{\"title\":\"J\",\"steps\":[{\"label\":\"A\",\"image\":\"assets/image-4.svg\"},{\"label\":\"B\",\"markdown\":\"![m](assets/image-5.svg)\"}]}\n```\n\n> ```reze-steps\n> ## Q\n> ![q](assets/image-6.svg)\n> ```\n");
        // Every packed picture is one the PDF typesetter finds.
        let mut sources = crate::image_sources(&doc.markdown); sources.sort();
        assert_eq!(sources, doc.assets.keys().cloned().collect::<Vec<_>>());
    }
    #[test] fn packing_a_bundle_keeps_its_own_pictures_and_names() {
        let svg = format!("data:image/svg+xml;base64,{}", STANDARD.encode(b"<svg xmlns='http://www.w3.org/2000/svg'/>"));
        let held = BTreeMap::from([("assets/old.svg".to_owned(), svg.clone()), ("assets/image-1.svg".to_owned(), svg.clone())]);
        let note = "```reze-steps\n{\"title\":\"J\",\"steps\":[{\"label\":\"A\",\"image\":\"assets/old.svg\"},{\"label\":\"B\"}]}\n```\n\n![[assets/image-1.svg]] ![n](new.svg) ![k](assets/kept.svg) ![x](missing.svg)";
        let doc = pack_into(note, held, |source| Ok((source != "missing.svg").then(|| svg.clone()))).unwrap();
        assert_eq!(doc.assets.keys().collect::<Vec<_>>(), ["assets/image-1.svg", "assets/image-2.svg", "assets/kept.svg", "assets/old.svg"]);
        assert!(doc.markdown.ends_with("![[assets/image-1.svg]] ![n](assets/image-2.svg) ![k](assets/kept.svg) ![x](missing.svg)"), "{}", doc.markdown);
    }
    #[test] fn local_pictures_ignore_queries_and_never_read_web_or_outside_paths() {
        let dir = std::env::temp_dir().join(format!("reze-local-image-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("note/assets")).unwrap();
        std::fs::write(dir.join("note/assets/a b.svg"), b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        std::fs::write(dir.join("out.svg"), b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        let root = dir.join("note");
        assert!(local_image(&root, "assets/a%20b.svg?v=1#top").unwrap().starts_with("data:image/svg+xml;base64,"));
        for bad in ["//cdn.test/a.svg", "https://x.test/a.svg", "../out.svg", "assets/missing.svg"] { assert!(local_image(&root, bad).is_err(), "{bad}"); }
        // Saving a bundle as Markdown writes its pictures beside it, once.
        let assets = BTreeMap::from([("assets/p.svg".to_owned(), format!("data:image/svg+xml;base64,{}", STANDARD.encode(b"<svg xmlns='http://www.w3.org/2000/svg'/>")))]);
        let out = dir.join("md");
        assert_eq!(write_assets(&out, &assets).unwrap().len(), 1);
        assert!(write_assets(&out, &assets).unwrap().is_empty());
        std::fs::write(out.join("assets/p.svg"), b"<svg xmlns='http://www.w3.org/2000/svg'><g/></svg>").unwrap();
        assert!(write_assets(&out, &assets).is_err());
        // A picture written out as its own file is inert.
        let script = BTreeMap::from([("assets/s.svg".to_owned(), format!("data:image/svg+xml;base64,{}", STANDARD.encode(b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script><rect width='2' height='2'/></svg>")))]);
        write_assets(&dir.join("inert"), &script).unwrap();
        let written = std::fs::read_to_string(dir.join("inert/assets/s.svg")).unwrap();
        assert!(!written.contains("script") && written.contains("rect"), "{written}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test] fn round_trips_markdown_without_putting_bytes_in_the_editor() {
        let doc = PortableDocument::new("![Proof](assets/proof.svg)\n\n```mermaid\nA --> B\n```".into(), BTreeMap::from([("assets/proof.svg".into(), format!("data:image/svg+xml;base64,{}", STANDARD.encode(b"<svg xmlns='http://www.w3.org/2000/svg'/>")))]));
        let reopened = PortableDocument::decode(&doc.encode().unwrap()).unwrap();
        assert_eq!(reopened.markdown, doc.markdown); assert_eq!(reopened.assets, doc.assets); assert!(!reopened.markdown.contains("base64"));
    }
    #[test] fn rejects_traversal_active_payloads_and_unknown_versions() {
        for name in ["../x", "assets/../x", "assets/x/y", "/x", "assets/.", "assets/.."] {
            assert!(!asset_name(name));
            assert!(!new_asset_name(name));
        }
        let svg_bytes = b"<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24'><rect width='24' height='24' fill='#386a57'/></svg>";
        let svg_data = format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg_bytes));
        let max_new_key = format!("assets/{}.svg", "a".repeat(146));
        let compat_mid_key = format!("assets/{}.svg", "a".repeat(147));
        let compat_max_key = format!("assets/{}.svg", "a".repeat(155));
        let over_compat_key = format!("assets/{}.svg", "a".repeat(156));
        assert!(new_asset_name(&max_new_key));
        assert!(asset_name(&max_new_key));
        for compat_key in [&compat_mid_key, &compat_max_key] {
            assert!(!new_asset_name(compat_key));
            assert!(asset_name(compat_key));
            let initial_md = format!("# Legacy bundle\n\n![Diagram](<{compat_key}>)\n");
            let legacy = PortableDocument::new(initial_md.clone(), BTreeMap::from([(compat_key.clone(), svg_data.clone())]));
            let mut reopened = PortableDocument::decode_bytes(&legacy.encode_compressed().unwrap()).unwrap();
            assert_eq!(reopened.markdown, initial_md);
            assert_eq!(image_bytes(&reopened.assets[compat_key]).unwrap().1, svg_bytes);
            let pdf_assets = std::collections::HashMap::from([(compat_key.clone(), image_bytes(&reopened.assets[compat_key]).unwrap().1)]);
            let pdf = crate::export(&reopened.markdown, &crate::PdfOptions::default(), &pdf_assets).unwrap();
            assert!(pdf.starts_with(b"%PDF-"));
            reopened.markdown.push_str("\nUpdated note paragraph.\n");
            let resaved = PortableDocument::decode_bytes(&reopened.encode_compressed().unwrap()).unwrap();
            assert!(resaved.markdown.contains(compat_key));
            assert_eq!(image_bytes(&resaved.assets[compat_key]).unwrap().1, svg_bytes);
        }
        for invalid in [over_compat_key.as_str(), "assets/.", "assets/.."] {
            assert!(!new_asset_name(invalid));
            assert!(!asset_name(invalid));
            assert!(PortableDocument::new("notes".into(), BTreeMap::from([(invalid.to_string(), svg_data.clone())])).validate().is_err());
        }
        assert!(image_bytes("data:text/html;base64,eA==").is_err());
        let mut doc = PortableDocument::new("notes".into(), BTreeMap::new()); doc.version = 2; assert!(doc.encode().is_err());
    }
    #[test] fn compressed_v1_round_trip_is_deterministic_and_preserves_assets() {
        let svg = "<svg xmlns='http://www.w3.org/2000/svg'><text>α</text></svg>".as_bytes();
        let doc = PortableDocument::new("# α\n\n![Proof](assets/proof.svg)\n".into(), BTreeMap::from([("assets/proof.svg".into(), format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg)))]));
        let first = doc.encode_compressed().unwrap();
        assert_eq!(first, doc.encode_compressed().unwrap());
        assert_eq!(&first[..2], &[0x1f, 0x8b]);
        let reopened = PortableDocument::decode_bytes(&first).unwrap();
        assert_eq!(reopened.markdown, doc.markdown);
        assert_eq!(image_bytes(&reopened.assets["assets/proof.svg"]).unwrap().1, svg);
        assert_eq!(PortableDocument::decode(&doc.encode().unwrap()).unwrap().markdown, doc.markdown);
    }
    #[test] fn rejects_truncated_and_concatenated_gzip_members() {
        let doc = PortableDocument::new("source".into(), BTreeMap::new());
        let encoded = doc.encode_compressed().unwrap();
        assert!(PortableDocument::decode_bytes(&encoded[..encoded.len()-2]).is_err());
        let mut joined = encoded.clone(); joined.extend_from_slice(&encoded);
        assert!(PortableDocument::decode_bytes(&joined).is_err());
        let mut trailing = encoded.clone(); trailing.push(0);
        assert!(PortableDocument::decode_bytes(&trailing).is_err());
    }
    #[test] fn decodes_and_round_trips_existing_159_char_basename_and_caps_new_names_at_150() {
        let svg_bytes = b"<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'><circle cx='8' cy='8' r='6' fill='#386a57'/></svg>";
        let svg_data = format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg_bytes));
        let basename_159 = format!("{}.svg", "b".repeat(155));
        assert_eq!(basename_159.len(), 159);
        let key_159 = format!("assets/{basename_159}");
        let markdown = format!("# Existing Envelope\n\n![Figure](<{key_159}>)\n");
        let raw_envelope = serde_json::json!({
            "format": "reze-note",
            "version": 1,
            "markdown": markdown,
            "assets": { &key_159: svg_data },
        })
        .to_string();

        let decoded = PortableDocument::decode(&raw_envelope).unwrap();
        assert_eq!(decoded.markdown, markdown);
        assert_eq!(image_bytes(&decoded.assets[&key_159]).unwrap().1, svg_bytes);

        let reencoded_json = decoded.encode().unwrap();
        let reopened_json = PortableDocument::decode(&reencoded_json).unwrap();
        assert_eq!(reopened_json.markdown, markdown);
        assert_eq!(reopened_json.assets, decoded.assets);

        let reencoded_gzip = decoded.encode_compressed().unwrap();
        let reopened_gzip = PortableDocument::decode_bytes(&reencoded_gzip).unwrap();
        assert_eq!(reopened_gzip.markdown, markdown);
        assert_eq!(image_bytes(&reopened_gzip.assets[&key_159]).unwrap().1, svg_bytes);

        let max_new_150 = format!("assets/{}.svg", "b".repeat(146));
        let over_new_151 = format!("assets/{}.svg", "b".repeat(147));
        assert_eq!(max_new_150.strip_prefix("assets/").unwrap().len(), 150);
        assert_eq!(over_new_151.strip_prefix("assets/").unwrap().len(), 151);
        assert!(new_asset_name(&max_new_150));
        assert!(!new_asset_name(&over_new_151));
        assert!(!new_asset_name(&key_159));
    }
}

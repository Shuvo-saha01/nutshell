//! Built-in page operations on PDFs: merge, split, extract and rotate.
//!
//! Pages are copied into a new document together with everything they use
//! (fonts, images, annotations), never their old page tree: attributes a
//! page inherits from that tree (resources, page size, rotation) are copied
//! onto the page first. Links to pages that aren't copied are dropped.
//! Rotating changes the pages' /Rotate entry in place; nothing is re-rendered.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};

use super::poppler::parse_range;
use crate::conversion::{ConvertError, ConvertOptions, Ctx, Produced};

/// Page attributes a page may inherit from its ancestors in the page tree.
const INHERITABLE: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

fn read_err(e: impl std::fmt::Display) -> ConvertError {
    ConvertError::engine("This PDF appears to be damaged and couldn't be read.", e.to_string())
}

fn write_err(e: impl std::fmt::Display) -> ConvertError {
    ConvertError::engine("The PDF couldn't be written.", e.to_string())
}

pub fn load(path: &Path) -> Result<Document, ConvertError> {
    let doc = Document::load(path).map_err(read_err)?;
    // lopdf opens PDFs that only restrict permissions (empty user
    // password) by itself; anything else needs the password.
    if doc.is_encrypted() && doc.authenticate_password("").is_err() {
        return Err(ConvertError::InvalidInput("This PDF is password-protected. Remove the password and try again.".into()));
    }
    if doc.get_pages().is_empty() {
        return Err(ConvertError::engine("This PDF has no pages.", "pages=0"));
    }
    Ok(doc)
}

fn is_page_node(o: &Object) -> bool {
    o.as_dict().ok().and_then(|d| d.get(b"Type").ok()).and_then(|t| t.as_name().ok()).is_some_and(|n| n == b"Page" || n == b"Pages")
}

/// A page's dictionary with inherited attributes made explicit and its
/// link to the old page tree removed.
fn page_dict(doc: &Document, page: ObjectId) -> Result<Dictionary, ConvertError> {
    let mut dict = doc.get_dictionary(page).map_err(read_err)?.clone();
    let mut parent = dict.get(b"Parent").and_then(Object::as_reference).ok();
    let mut depth = 0;
    while let Some(id) = parent {
        depth += 1;
        let Ok(node) = doc.get_dictionary(id) else { break };
        if depth > 64 {
            break; // a cycle in a damaged file
        }
        for key in INHERITABLE {
            if !dict.has(key) {
                if let Ok(v) = node.get(key) {
                    dict.set(key.to_vec(), v.clone());
                }
            }
        }
        parent = node.get(b"Parent").and_then(Object::as_reference).ok();
    }
    dict.remove(b"Parent");
    // article threads point into the old document's structure
    dict.remove(b"B");
    Ok(dict)
}

/// Deep copy of objects from source documents into a new one.
struct Copier<'a> {
    out: Document,
    sources: Vec<&'a Document>,
    copied: HashMap<(usize, ObjectId), ObjectId>,
    /// Pages being copied, with their new ids (allocated up front so links
    /// between them survive).
    pages: HashMap<(usize, ObjectId), ObjectId>,
}

impl<'a> Copier<'a> {
    fn object(&mut self, src: usize, obj: &Object) -> Object {
        match obj {
            Object::Reference(id) => self.reference(src, *id),
            Object::Array(items) => Object::Array(items.iter().map(|o| self.object(src, o)).collect()),
            Object::Dictionary(d) => Object::Dictionary(self.dict(src, d)),
            Object::Stream(s) => {
                let mut copy = s.clone();
                copy.dict = self.dict(src, &s.dict);
                Object::Stream(copy)
            }
            other => other.clone(),
        }
    }

    fn dict(&mut self, src: usize, d: &Dictionary) -> Dictionary {
        let mut out = Dictionary::new();
        for (k, v) in d.iter() {
            // Parent links lead back into the old page or form tree.
            if k.as_slice() != b"Parent" {
                out.set(k.clone(), self.object(src, v));
            }
        }
        out
    }

    fn reference(&mut self, src: usize, id: ObjectId) -> Object {
        if let Some(&new) = self.pages.get(&(src, id)).or_else(|| self.copied.get(&(src, id))) {
            return Object::Reference(new);
        }
        let doc: &'a Document = self.sources[src];
        let Some(target) = doc.objects.get(&id) else { return Object::Null };
        if is_page_node(target) {
            return Object::Null; // a page that isn't copied, or the old page tree
        }
        let new = self.out.new_object_id();
        self.copied.insert((src, id), new);
        self.out.objects.insert(new, Object::Null);
        let copy = self.object(src, target);
        self.out.objects.insert(new, copy);
        Object::Reference(new)
    }
}

/// A new document made of the given pages, in order.
fn assemble(sources: &[&Document], pages: &[(usize, ObjectId)]) -> Result<Document, ConvertError> {
    let mut c = Copier { out: Document::with_version("1.7"), sources: sources.to_vec(), copied: HashMap::new(), pages: HashMap::new() };
    let tree = c.out.new_object_id();
    for &key in pages {
        if !c.pages.contains_key(&key) {
            let id = c.out.new_object_id();
            c.pages.insert(key, id);
        }
    }
    let mut kids = Vec::with_capacity(pages.len());
    for &(src, page) in pages {
        let new = c.pages[&(src, page)];
        let dict = page_dict(sources[src], page)?;
        let mut copy = c.dict(src, &dict);
        copy.set("Parent", tree);
        c.out.objects.insert(new, Object::Dictionary(copy));
        kids.push(Object::Reference(new));
    }
    let count = kids.len() as i64;
    c.out.objects.insert(tree, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let catalog = c.out.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    c.out.trailer.set("Root", catalog);
    Ok(c.out)
}

fn save(doc: &mut Document, out: &Path) -> Result<(), ConvertError> {
    doc.compress();
    doc.save(out).map_err(write_err)?;
    Ok(())
}

/// Run CPU-bound PDF work off the async threads.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, ConvertError> + Send + 'static) -> Result<T, ConvertError> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ConvertError::engine("The PDF tool crashed.", e.to_string()))?
}

/// Selected page numbers (1-based) and their object ids.
fn selected(doc: &Document, range: Option<&str>) -> Result<Vec<(u32, ObjectId)>, ConvertError> {
    let all = doc.get_pages();
    let numbers = parse_range(range, all.len() as u32)?;
    Ok(numbers.into_iter().filter_map(|n| all.get(&n).map(|&id| (n, id))).collect())
}

pub async fn merge(ctx: &Ctx, inputs: &[PathBuf]) -> Result<Vec<Produced>, ConvertError> {
    let n = inputs.len();
    let mut docs = Vec::with_capacity(n);
    for (i, input) in inputs.iter().enumerate() {
        ctx.check()?;
        ctx.report(Some(i as f32 / n as f32 * 0.6), format!("Reading PDF {} of {n}", i + 1));
        let p = input.clone();
        let name = input.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let doc = blocking(move || load(&p)).await.map_err(|e| match e {
            ConvertError::InvalidInput(m) => ConvertError::InvalidInput(format!("“{name}”: {m}")),
            ConvertError::Engine { message, detail } => ConvertError::Engine { message: format!("“{name}”: {message}"), detail },
            other => other,
        })?;
        docs.push(doc);
    }
    ctx.check()?;
    ctx.report(Some(0.7), "Merging pages");
    let out = ctx.work.join("out.pdf");
    let out2 = out.clone();
    blocking(move || {
        let refs: Vec<&Document> = docs.iter().collect();
        let pages: Vec<(usize, ObjectId)> =
            docs.iter().enumerate().flat_map(|(i, d)| d.get_pages().into_values().map(move |id| (i, id))).collect();
        save(&mut assemble(&refs, &pages)?, &out2)
    })
    .await?;
    Ok(Produced::single(out))
}

pub async fn split(ctx: &Ctx, input: &Path, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Reading PDF");
    let p = input.to_path_buf();
    let doc = std::sync::Arc::new(blocking(move || load(&p)).await?);
    let total = doc.get_pages().len() as u32;
    let pages = selected(&doc, opts.page_range.as_deref())?;
    let dir = ctx.subdir("split")?;
    let width = total.to_string().len().max(2);
    let mut out = Vec::with_capacity(pages.len());
    for (i, &(number, id)) in pages.iter().enumerate() {
        ctx.check()?;
        ctx.report(Some(i as f32 / pages.len() as f32 * 0.95), format!("Saving page {number} of {total}"));
        let path = dir.join(format!("p{number:05}.pdf"));
        let (doc, path2) = (doc.clone(), path.clone());
        blocking(move || save(&mut assemble(&[&doc], &[(0, id)])?, &path2)).await?;
        let suffix = if total == 1 { String::new() } else { format!("-{number:0width$}") };
        out.push(Produced { path, suffix });
    }
    Ok(out)
}

pub async fn extract(ctx: &Ctx, input: &Path, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    let range = opts.page_range.as_deref().map(str::trim).filter(|r| !r.is_empty());
    let Some(range) = range.map(str::to_string) else {
        return Err(ConvertError::InvalidInput("Type the pages to extract, for example 2-5.".into()));
    };
    ctx.report(None, "Extracting pages");
    let (p, out) = (input.to_path_buf(), ctx.work.join("out.pdf"));
    let out2 = out.clone();
    blocking(move || {
        let doc = load(&p)?;
        let pages: Vec<(usize, ObjectId)> = selected(&doc, Some(&range))?.into_iter().map(|(_, id)| (0, id)).collect();
        save(&mut assemble(&[&doc], &pages)?, &out2)
    })
    .await?;
    Ok(Produced::single(out))
}

/// The rotation a page shows with (its own or inherited), normalised to 0–270.
fn current_rotation(doc: &Document, page: ObjectId) -> i64 {
    page_dict(doc, page).ok().and_then(|d| d.get(b"Rotate").ok().and_then(|r| r.as_i64().ok())).unwrap_or(0).rem_euclid(360)
}

pub async fn rotate(ctx: &Ctx, input: &Path, opts: &ConvertOptions) -> Result<Vec<Produced>, ConvertError> {
    let angle = i64::from(opts.angle.unwrap_or(90));
    if ![90, 180, 270].contains(&angle) {
        return Err(ConvertError::InvalidInput("Pages can be turned by 90, 180 or 270 degrees.".into()));
    }
    ctx.report(None, "Rotating pages");
    let (p, out) = (input.to_path_buf(), ctx.work.join("out.pdf"));
    let out2 = out.clone();
    let range = opts.page_range.clone();
    blocking(move || {
        let mut doc = load(&p)?;
        for (_, id) in selected(&doc, range.as_deref())? {
            let r = (current_rotation(&doc, id) + angle) % 360;
            if let Ok(Object::Dictionary(d)) = doc.get_object_mut(id) {
                d.set("Rotate", r);
            }
        }
        // Saved without the encryption it was opened through, and with a
        // plain trailer (a cross-reference stream's keys don't apply to the
        // table lopdf writes).
        doc.encryption_state = None;
        let mut trailer = Dictionary::new();
        for key in [&b"Root"[..], b"Info", b"ID"] {
            if let Ok(v) = doc.trailer.get(key) {
                trailer.set(key.to_vec(), v.clone());
            }
        }
        doc.trailer = trailer;
        save(&mut doc, &out2)
    })
    .await?;
    Ok(Produced::single(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::Stream;

    /// A PDF with `n` pages under an intermediate Pages node that supplies
    /// the size, resources and rotation, and a link from page 1 to page 2.
    fn sample(n: usize) -> Document {
        let mut doc = Document::with_version("1.5");
        let root_tree = doc.new_object_id();
        let mid = doc.new_object_id();
        let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let mut kids = vec![];
        for i in 0..n {
            let content = doc.add_object(Stream::new(dictionary! {}, format!("BT /F1 12 Tf 72 720 Td (Page {}) Tj ET", i + 1).into_bytes()));
            let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => mid, "Contents" => content });
            kids.push(Object::Reference(page));
        }
        if n > 1 {
            let (a, b) = (kids[0].as_reference().unwrap(), kids[1].as_reference().unwrap());
            let link = doc.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 10.into(), 10.into()],
                "Dest" => vec![Object::Reference(b), "Fit".into()],
            });
            doc.get_object_mut(a).unwrap().as_dict_mut().unwrap().set("Annots", vec![Object::Reference(link)]);
        }
        doc.objects.insert(
            mid,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Parent" => root_tree, "Kids" => kids, "Count" => n as i64,
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
                "Rotate" => 90,
            }),
        );
        doc.objects.insert(
            root_tree,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(mid)], "Count" => n as i64,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root_tree });
        doc.trailer.set("Root", catalog);
        doc
    }

    fn roundtrip(doc: &mut Document) -> Document {
        let mut buf = Vec::new();
        doc.save_to(&mut buf).unwrap();
        Document::load_mem(&buf).unwrap()
    }

    #[test]
    fn copied_pages_keep_inherited_attributes() {
        let src = sample(3);
        let mut out = assemble(&[&src], &[(0, src.get_pages()[&3])]).unwrap();
        let out = roundtrip(&mut out);
        let pages = out.get_pages();
        assert_eq!(pages.len(), 1);
        let page = out.get_dictionary(pages[&1]).unwrap();
        assert!(page.has(b"MediaBox") && page.has(b"Resources"));
        assert_eq!(page.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
        // only the one page and its own objects were copied
        assert!(out.objects.len() < src.objects.len());
    }

    #[test]
    fn links_survive_only_between_copied_pages() {
        let src = sample(3);
        let p = src.get_pages();
        let link_dest = |doc: &Document| -> Object {
            let page = doc.get_dictionary(doc.get_pages()[&1]).unwrap();
            let annot = page.get(b"Annots").unwrap().as_array().unwrap()[0].as_reference().unwrap();
            doc.get_dictionary(annot).unwrap().get(b"Dest").unwrap().as_array().unwrap()[0].clone()
        };
        let both = roundtrip(&mut assemble(&[&src], &[(0, p[&1]), (0, p[&2])]).unwrap());
        assert_eq!(link_dest(&both).as_reference().unwrap(), both.get_pages()[&2]);
        let alone = roundtrip(&mut assemble(&[&src], &[(0, p[&1])]).unwrap());
        assert!(matches!(link_dest(&alone), Object::Null));
    }

    #[test]
    fn merging_two_documents() {
        let (a, b) = (sample(2), sample(3));
        let pages: Vec<_> = [&a, &b].iter().enumerate().flat_map(|(i, d)| d.get_pages().into_values().map(move |id| (i, id))).collect();
        let out = roundtrip(&mut assemble(&[&a, &b], &pages).unwrap());
        assert_eq!(out.get_pages().len(), 5);
    }

    #[test]
    fn rotation_adds_to_inherited() {
        let src = sample(1);
        assert_eq!(current_rotation(&src, src.get_pages()[&1]), 90);
    }
}

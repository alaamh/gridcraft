//! Installed text faces: a workbook's own font family, or an installed stand-in for it, drawn as
//! embedded Type3 outlines instead of a non-embedded standard font.
//!
//! The font folders are indexed once (family names, weight, slant; no outlines are kept), and a
//! face is loaded the first time a family, weight and slant is asked for. Loaded faces live for
//! the rest of the process; at most [`MAX_FACES`] are kept, after which text falls back to the
//! standard fonts, and at most [`MAX_CHOSEN`] family choices are remembered, so a hostile workbook
//! naming thousands of families costs bounded memory.
use std::{
    borrow::Cow,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use skrifa::{FontRef, MetadataProvider, string::StringId};

use crate::{Error, Family, Font, arabic::Face};

/// Most faces loaded in one process.
pub(crate) const MAX_FACES: usize = 32;

/// Most (family, bold, italic) choices remembered in one process (RVW-751): past it a family not
/// seen before is drawn in the standard fonts, so the table stays bounded whatever a workbook names.
pub(crate) const MAX_CHOSEN: usize = 256;

/// A face [`Font::named`] resolved, by its place in the process's face table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FaceId(u16);

/// A loaded face and the standard font that stands in for the characters it lacks.
pub(crate) struct Installed {
    pub(crate) face: Face,
    pub(crate) fallback: Font,
    pub(crate) has_arabic: bool,
}

/// One font file in the index: its names and style, not its outlines.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    path: PathBuf,
    /// Family and typographic family names, normalized ([`normalize`]).
    families: Vec<String>,
    weight: f32,
    italic: bool,
    variable: bool,
    condensed: bool,
}

#[derive(Default)]
struct Registry {
    faces: Vec<&'static Installed>,
    /// (family, bold, italic) to the face chosen for it; `None` when none was found.
    chosen: HashMap<(String, bool, bool), Option<FaceId>>,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(Mutex::default)
}

fn lock() -> std::sync::MutexGuard<'static, Registry> {
    registry().lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The face behind an id.
pub(crate) fn get(id: FaceId) -> Option<&'static Installed> {
    lock().faces.get(usize::from(id.0)).copied()
}

/// Lower case, single spaces: "Times  New Roman" and "times new roman" are one family.
fn normalize(name: &str) -> String {
    name.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// The installed faces that stand in for a family no installed face has, best first: faces drawn
/// to the same widths first (so the printed columns match the workbook's), then common faces of
/// the same kind.
fn stand_ins(family: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = match family {
        "calibri" => vec!["carlito"],
        "cambria" => vec!["caladea"],
        "arial" | "helvetica" | "helvetica neue" => vec!["liberation sans", "arimo", "arial", "helvetica"],
        "times new roman" | "times" => vec!["liberation serif", "tinos", "times new roman", "times"],
        "courier new" | "courier" => vec!["liberation mono", "cousine", "courier new", "courier"],
        _ => Vec::new(),
    };
    out.extend_from_slice(match Font::family_for(family) {
        Family::Sans => &["liberation sans", "arimo", "arial", "inter", "noto sans", "dejavu sans", "dubai"][..],
        Family::Serif => &["liberation serif", "tinos", "times new roman", "noto serif", "dejavu serif"][..],
        Family::Mono => &["liberation mono", "cousine", "courier new", "dejavu sans mono", "noto sans mono"][..],
    });
    out
}

/// The face for `family` at a weight and slant, loading it on first use; `None` when no
/// installed face has that family or a stand-in for it.
pub(crate) fn resolve(family: &str, bold: bool, italic: bool) -> Option<FaceId> {
    let family = normalize(family);
    let key = (family, bold, italic);
    {
        let registry = lock();
        if let Some(known) = registry.chosen.get(&key) {
            return *known;
        }
        // A new family past the bound is drawn in the standard fonts, not remembered (RVW-751);
        // with every face slot taken nothing could be loaded, so no file is read either.
        if registry.full() {
            return None;
        }
    }
    let found =
        choose(index(), &key.0, bold, italic).and_then(|entry| load(entry, Font::styled(Font::family_for(&key.0), bold, italic), bold, italic));
    let mut registry = lock();
    // Another thread may have resolved the same key meanwhile: keep its answer.
    if let Some(known) = registry.chosen.get(&key) {
        return *known;
    }
    let id = found.and_then(|installed| push(&mut registry, installed));
    registry.remember(key, id);
    id
}

impl Registry {
    /// No new family can be chosen: the choice table or the face table is at its bound.
    fn full(&self) -> bool {
        self.chosen.len() >= MAX_CHOSEN || self.faces.len() >= MAX_FACES
    }

    /// Remembers a choice while the table is under [`MAX_CHOSEN`].
    fn remember(&mut self, key: (String, bool, bool), id: Option<FaceId>) {
        if self.chosen.len() < MAX_CHOSEN {
            self.chosen.insert(key, id);
        }
    }
}

/// Resolves `family` in the given folders only, bypassing the process index and its cache.
#[cfg(test)]
pub(crate) fn resolve_in(dirs: &[PathBuf], family: &str, bold: bool, italic: bool) -> Option<FaceId> {
    let entries = build_index(dirs);
    let family = normalize(family);
    let entry = choose(&entries, &family, bold, italic)?;
    let installed = load(entry, Font::styled(Font::family_for(&family), bold, italic), bold, italic)?;
    push(&mut lock(), installed)
}

fn push(registry: &mut Registry, installed: Installed) -> Option<FaceId> {
    if registry.faces.len() >= MAX_FACES {
        return None;
    }
    let id = FaceId(u16::try_from(registry.faces.len()).ok()?);
    // Bounded by MAX_FACES: each face lives for the rest of the process, like the Arabic faces.
    registry.faces.push(Box::leak(Box::new(installed)));
    Some(id)
}

fn load(entry: &Entry, fallback: Font, bold: bool, italic: bool) -> Option<Installed> {
    let bytes = crate::arabic::read_font_file(&entry.path)?;
    let mut face = Face::parse(Cow::Owned(bytes), bold).ok()?;
    face.synthetic_bold = bold && !entry.variable && entry.weight < 600.0;
    face.synthetic_italic = italic && !entry.italic;
    let has_arabic = face.font().is_ok_and(|font| "العربية".chars().all(|ch| font.charmap().map(ch).is_some()));
    Some(Installed { face, fallback, has_arabic })
}

/// The best entry for a family: an exact family name first, then a family that starts with it
/// ("Dubai W23 Bold" for "Dubai"), then the stand-ins in order.
fn choose<'a>(entries: &'a [Entry], family: &str, bold: bool, italic: bool) -> Option<&'a Entry> {
    let names = std::iter::once(family).chain(stand_ins(family).into_iter().filter(|name| *name != family));
    for name in names {
        if name.is_empty() {
            continue;
        }
        let exact = entries.iter().filter(|e| e.families.iter().any(|f| f == name));
        if let Some(best) = best(exact, bold, italic) {
            return Some(best);
        }
        let prefix = format!("{name} ");
        let longer = entries.iter().filter(|e| e.families.iter().any(|f| f.starts_with(&prefix)));
        if let Some(best) = best(longer, bold, italic) {
            return Some(best);
        }
    }
    None
}

/// Lower is better: the weight nearest the request, a real bold before an emboldened regular, the
/// requested slant, a normal width.
fn score(entry: &Entry, bold: bool, italic: bool) -> u32 {
    let target = if bold { 700.0 } else { 400.0 };
    let mut score = if entry.variable { 0 } else { (entry.weight - target).abs().min(1000.0) as u32 };
    if bold && !entry.variable && entry.weight < 600.0 {
        score += 10_000;
    }
    match (italic, entry.italic) {
        (false, true) => score += 20_000,
        (true, false) => score += 5_000,
        _ => {}
    }
    if entry.condensed {
        score += 3_000;
    }
    score
}

fn best<'a>(entries: impl Iterator<Item = &'a Entry>, bold: bool, italic: bool) -> Option<&'a Entry> {
    // min_by_key keeps the first of equal scores: folders in order, names sorted.
    entries.min_by_key(|e| score(e, bold, italic))
}

/// The process's index of the system font folders, built on first use.
fn index() -> &'static [Entry] {
    static INDEX: OnceLock<Vec<Entry>> = OnceLock::new();
    INDEX.get_or_init(|| build_index(&crate::arabic::system_font_dirs()))
}

/// Indexes every `.ttf` and `.otf` file under `dirs` (bounded like the Arabic search). Files that
/// cannot be read or parsed are skipped.
pub(crate) fn build_index(dirs: &[PathBuf]) -> Vec<Entry> {
    let mut files = Vec::new();
    for dir in dirs {
        crate::arabic::collect_font_files(dir, 0, &mut files);
        if files.len() >= crate::arabic::MAX_FONT_FILES {
            break;
        }
    }
    files.truncate(crate::arabic::MAX_FONT_FILES);
    files.iter().filter_map(|path| entry(path)).collect()
}

fn entry(path: &Path) -> Option<Entry> {
    let bytes = crate::arabic::read_font_file(path)?;
    let font = FontRef::from_index(&bytes, 0).ok()?;
    let mut families = Vec::new();
    for id in [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME] {
        for name in font.localized_strings(id) {
            let name = normalize(&name.chars().collect::<String>());
            if !name.is_empty() && !families.contains(&name) {
                families.push(name);
            }
        }
    }
    if families.is_empty() {
        return None;
    }
    let attributes = font.attributes();
    Some(Entry {
        path: path.to_path_buf(),
        families,
        weight: attributes.weight.value(),
        italic: attributes.style != skrifa::attribute::Style::Normal,
        variable: font.axes().iter().any(|axis| axis.tag() == skrifa::raw::types::Tag::new(b"wght")),
        condensed: attributes.stretch.ratio() < 0.95,
    })
}

/// Errors a face's outlines can raise are reported like the Arabic face's.
pub(crate) fn missing() -> Error {
    Error("Unknown PDF text face".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workbook_naming_many_families_keeps_a_bounded_choice_table() {
        let mut registry = Registry::default();
        for n in 0..MAX_CHOSEN + 64 {
            if !registry.full() {
                registry.remember((format!("hostile family {n}"), n % 2 == 0, false), None);
            }
            registry.remember((format!("hostile family {n}"), true, true), None);
        }
        assert_eq!(registry.chosen.len(), MAX_CHOSEN);
        assert!(registry.full(), "a new family past the bound is not chosen");
    }

    fn entry(name: &str, weight: f32, italic: bool) -> Entry {
        Entry { path: PathBuf::from(name), families: vec![normalize(name)], weight, italic, variable: false, condensed: false }
    }

    #[test]
    fn a_family_is_found_by_its_own_name_before_any_stand_in() {
        let entries = [entry("Liberation Sans", 400.0, false), entry("Dubai", 400.0, false)];
        assert_eq!(choose(&entries, "dubai", false, false).map(|e| e.path.clone()), Some(PathBuf::from("Dubai")));
        assert_eq!(choose(&entries, "calibri", false, false).map(|e| e.path.clone()), Some(PathBuf::from("Liberation Sans")), "a sans stand-in");
        assert!(choose(&entries, "consolas", false, false).is_none(), "a monospaced family never borrows a sans face");
    }

    #[test]
    fn one_family_per_weight_is_found_by_its_prefix() {
        let entries = [entry("House W23 Regular", 400.0, false), entry("House W23 Bold", 700.0, false), entry("House W23 Light", 300.0, false)];
        assert_eq!(choose(&entries, "house", true, false).map(|e| e.path.clone()), Some(PathBuf::from("House W23 Bold")));
        assert_eq!(choose(&entries, "house", false, false).map(|e| e.path.clone()), Some(PathBuf::from("House W23 Regular")));
        assert!(choose(&entries, "hou", false, false).is_none(), "a prefix ends at a word");
    }

    #[test]
    fn the_weight_and_slant_nearest_the_request_win() {
        let entries = [entry("Inter", 400.0, false), entry("Inter", 700.0, false), entry("Inter", 400.0, true)];
        let pick = |bold, italic| choose(&entries, "inter", bold, italic).map(|e| (e.weight, e.italic));
        assert_eq!(pick(false, false), Some((400.0, false)));
        assert_eq!(pick(true, false), Some((700.0, false)));
        assert_eq!(pick(false, true), Some((400.0, true)));
        assert_eq!(pick(true, true), Some((700.0, false)), "bold upright, slanted when drawn, before a regular italic emboldened");
        assert_eq!(normalize("  Times   New Roman "), "times new roman");
    }

    #[test]
    fn a_folder_without_fonts_resolves_nothing() {
        let dir = std::env::temp_dir().join(format!("gridcraft-faces-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok();
        std::fs::write(dir.join("Fake.ttf"), b"not a font").ok();
        assert!(build_index(std::slice::from_ref(&dir)).is_empty());
        assert!(resolve_in(std::slice::from_ref(&dir), "Calibri", false, false).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}

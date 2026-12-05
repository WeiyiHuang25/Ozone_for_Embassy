//! The layout index uses section-relative DIE offsets, including cross-unit references.
use anyhow::{Result, ensure};
use gimli::{self as g, AttributeValue as A, Dwarf, EndianSlice, RunTimeEndian};
use object::{Object, ObjectSection};
use regex::Regex;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

type R<'a> = EndianSlice<'a, RunTimeEndian>;
pub type Id = usize;
pub struct Node {
    pub tag: g::DwTag,
    pub name: String,
    pub full: String,
    pub children: Vec<Id>,
    pub ty: Option<Id>,
    pub size: Option<u64>,
    pub alignment: Option<u64>,
    pub offset: Option<u64>,
    pub discr: Option<Id>,
    pub value: Option<u64>,
    pub has_discr_list: bool,
    pub line: Option<String>,
    pub address: Option<u64>,
    pub symbol: String,
}
#[derive(Default)]
pub struct Index {
    pub nodes: HashMap<Id, Node>,
    pub versions: BTreeSet<String>,
    pub pool_vars: Vec<Id>,
    pub headers: Vec<Id>,
    pub storage: HashMap<String, Vec<Id>>,
}
impl Index {
    pub fn children(&self, id: Id, tag: g::DwTag) -> impl Iterator<Item = (Id, &Node)> {
        self.nodes
            .get(&id)
            .into_iter()
            .flat_map(|n| &n.children)
            .filter_map(move |i| self.nodes.get(i).filter(|n| n.tag == tag).map(|n| (*i, n)))
    }
    pub fn field(&self, id: Id, name: &str) -> Option<&Node> {
        self.children(id, g::DW_TAG_member)
            .find(|(_, n)| n.name == name)
            .map(|(_, n)| n)
    }
    pub fn ty(&self, n: &Node) -> Option<&Node> {
        self.nodes.get(&n.ty?)
    }
}
fn string(d: &Dwarf<R>, u: &g::Unit<R>, val: A<R>) -> Option<String> {
    Some(d.attr_string(u, val).ok()?.to_string_lossy().into_owned())
}
pub fn version_regex() -> Regex {
    Regex::new(r"(?:^|/)embassy-executor-([0-9]+\.[0-9]+\.[0-9]+(?:[-+][a-zA-Z0-9.+-]+)?)(?:/|$)")
        .unwrap()
}
pub fn load(obj: &object::File, version: &Regex) -> Result<Index> {
    let endian = if obj.is_little_endian() {
        RunTimeEndian::Little
    } else {
        RunTimeEndian::Big
    };
    let sections = g::DwarfSections::load(|id| -> Result<Cow<'_, [u8]>> {
        Ok(match obj.section_by_name(id.name()) {
            Some(s) => s.uncompressed_data()?,
            None => Cow::Borrowed(&[]),
        })
    })?;
    let d = sections.borrow(|s| EndianSlice::new(s, endian));
    let mut idx = Index::default();
    let mut file_names = HashMap::<String, BTreeSet<String>>::new();
    let mut units = d.units();
    while let Some(header) = units.next()? {
        let u = d.unit(header)?;
        let mut files = HashMap::new();
        let mut record = |path: &str| {
            for cap in version.captures_iter(&path.replace('\\', "/")) {
                idx.versions.insert(cap[1].to_owned());
            }
        };
        for path in [&u.name, &u.comp_dir].into_iter().flatten() {
            record(&path.to_string_lossy());
        }
        if let Some(prog) = &u.line_program {
            let h = prog.header();
            for dir in h.include_directories() {
                if let Some(p) = string(&d, &u, *dir) {
                    record(&p);
                }
            }
            for (n, f) in h.file_names().iter().enumerate() {
                let Some(path) = string(&d, &u, f.path_name()) else {
                    continue;
                };
                record(&path);
                let mut path = path.replace('\\', "/");
                if !path.starts_with('/')
                    && path.as_bytes().get(1) != Some(&b':')
                    && (h.version() >= 5 || f.directory_index() != 0)
                    && let Some(dir) = f.directory(h).and_then(|v| string(&d, &u, v))
                    && !dir.is_empty()
                    && dir != "."
                {
                    path = format!("{}/{}", dir.replace('\\', "/").trim_end_matches('/'), path);
                }
                if !path.starts_with('/')
                    && path.as_bytes().get(1) != Some(&b':')
                    && let Some(dir) = &u.comp_dir
                {
                    let dir = dir.to_string_lossy().replace('\\', "/");
                    if !dir.is_empty() && dir != "." {
                        path = format!("{}/{}", dir.trim_end_matches('/'), path);
                    }
                }
                let name = path.rsplit('/').next().unwrap_or(&path);
                file_names
                    .entry(name.to_owned())
                    .or_default()
                    .insert(path.clone());
                files.insert(n as u64 + u64::from(h.version() < 5), path);
            }
        }
        let mut entries = u.entries();
        let mut depth = 0isize;
        let mut parents: Vec<Option<Id>> = Vec::new();
        let mut namespaces: Vec<(usize, String)> = Vec::new();
        while let Some((delta, e)) = entries.next_dfs()? {
            depth += delta;
            ensure!(depth >= 0, "Invalid DWARF depth");
            let level = depth as usize;
            parents.truncate(level);
            namespaces.retain(|(n, _)| *n < level);
            let parent = parents.last().copied().flatten();
            parents.push(None);
            let tag = e.tag();
            if !matches!(
                tag,
                g::DW_TAG_namespace
                    | g::DW_TAG_structure_type
                    | g::DW_TAG_member
                    | g::DW_TAG_variable
                    | g::DW_TAG_variant
                    | g::DW_TAG_variant_part
                    | g::DW_TAG_template_type_parameter
                    | g::DW_TAG_base_type
                    | g::DW_TAG_array_type
                    | g::DW_TAG_pointer_type
                    | g::DW_TAG_enumeration_type
                    | g::DW_TAG_union_type
            ) {
                continue;
            }
            let attr = |key| e.attr_value(key);
            let name = attr(g::DW_AT_name)?
                .and_then(|a| string(&d, &u, a))
                .unwrap_or_default();
            if tag == g::DW_TAG_namespace {
                namespaces.push((level, name));
                continue;
            }
            if tag == g::DW_TAG_variable && name != "POOL" {
                continue;
            }
            let id = e.offset().to_debug_info_offset(&u.header).unwrap().0;
            let reference = |a: Option<A<R>>| match a? {
                A::UnitRef(x) => x.to_debug_info_offset(&u.header).map(|v| v.0),
                A::DebugInfoRef(x) => Some(x.0),
                _ => None,
            };
            let num = |k| -> g::Result<Option<u64>> { Ok(attr(k)?.and_then(|a| a.udata_value())) };
            let full = if matches!(tag, g::DW_TAG_structure_type | g::DW_TAG_variable) {
                namespaces
                    .iter()
                    .map(|(_, n)| n.as_str())
                    .chain([name.as_str()])
                    .collect::<Vec<_>>()
                    .join("::")
            } else {
                String::new()
            };
            let mut address = None;
            let mut symbol = String::new();
            if tag == g::DW_TAG_variable {
                if let Some(A::Exprloc(expr)) = attr(g::DW_AT_location)? {
                    let mut ops = expr.operations(u.encoding());
                    address = match ops.next()? {
                        Some(g::Operation::Address { address }) => Some(address),
                        Some(g::Operation::AddressIndex { index }) => Some(d.address(&u, index)?),
                        _ => None,
                    };
                    if address.is_some() && ops.next()?.is_some() {
                        address = None;
                    }
                }
                symbol = attr(g::DW_AT_linkage_name)?
                    .and_then(|a| string(&d, &u, a))
                    .unwrap_or_default();
                idx.pool_vars.push(id);
            }
            if full == "embassy_executor::raw::TaskHeader" {
                idx.headers.push(id);
            }
            if full.starts_with("embassy_executor::raw::")
                && let Some(f) = name
                    .strip_prefix("TaskStorage<")
                    .and_then(|s| s.strip_suffix('>'))
                && let Some((prefix, _)) = f.rsplit_once("::")
            {
                idx.storage.entry(prefix.into()).or_default().push(id);
            }
            let line = if parent
                .and_then(|i| idx.nodes.get(&i))
                .is_some_and(|p| p.tag == g::DW_TAG_variant)
            {
                match (attr(g::DW_AT_decl_file)?, num(g::DW_AT_decl_line)?) {
                    (Some(A::FileIndex(f)), Some(l)) if l > 0 => {
                        files.get(&f).map(|p| format!("{p}:{l}"))
                    }
                    _ => None,
                }
            } else {
                None
            };
            if let Some(p) = parent.and_then(|i| idx.nodes.get_mut(&i)) {
                p.children.push(id);
            }
            *parents.last_mut().unwrap() = Some(id);
            idx.nodes.insert(
                id,
                Node {
                    tag,
                    name,
                    full,
                    children: vec![],
                    ty: reference(attr(g::DW_AT_type)?),
                    // DWARF defaults pointer size to the unit's address size.
                    size: num(g::DW_AT_byte_size)?.or_else(|| {
                        (tag == g::DW_TAG_pointer_type).then_some(u.encoding().address_size.into())
                    }),
                    alignment: num(g::DW_AT_alignment)?,
                    offset: num(g::DW_AT_data_member_location)?,
                    discr: reference(attr(g::DW_AT_discr)?),
                    value: num(g::DW_AT_discr_value)?,
                    has_discr_list: attr(g::DW_AT_discr_list)?.is_some(),
                    line,
                    address,
                    symbol,
                },
            );
        }
    }
    // Ozone accepts a basename when it uniquely identifies an image source.
    // Keep the compilation path whenever crates have identically named files.
    for node in idx.nodes.values_mut() {
        if let Some((path, line)) = node.line.as_deref().and_then(|s| s.rsplit_once(':'))
            && let Some(name) = path.rsplit('/').next()
            && file_names.get(name).is_some_and(|paths| paths.len() == 1)
        {
            node.line = Some(format!("{name}:{line}"));
        }
    }
    Ok(idx)
}

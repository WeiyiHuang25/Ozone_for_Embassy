mod dwarf;
mod layout;
mod panel;
mod project;
mod setup;
use anyhow::{Context, Result, bail, ensure};
use object::{Object, ObjectSection, ObjectSegment, ObjectSymbol};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

const VERSION: &str = "0.10.0";
const PLUGIN: &str = include_str!("../../ozone/Embassy.js");
#[derive(Serialize)]
struct Catalog<'a> {
    version: String,
    parser: &'a str,
    sha256: &'a str,
    layout: Option<layout::Header>,
    pools: Vec<layout::Pool>,
    notes: Vec<String>,
    ram: Vec<(u64, u64)>,
}
fn inspect<'a>(data: &[u8], digest: &'a str) -> Result<(Option<Catalog<'a>>, u8)> {
    let obj = object::File::parse(data)?;
    ensure!(
        obj.format() == object::BinaryFormat::Elf,
        "Expected an ELF file"
    );
    let re = dwarf::version_regex();
    let mut ix = dwarf::load(&obj, &re)?;
    let symbols: HashMap<_, _> = obj
        .symbols()
        .filter_map(|s| Some((s.name().ok()?, (s.address(), s.size()))))
        .collect();
    if ix.versions.is_empty()
        && let Some(section) = obj.section_by_name(".rodata")
    {
        let bytes = section.uncompressed_data()?;
        let path_re =
            regex::bytes::Regex::new(r"[/\\]embassy-executor-[0-9][^/\\\x00 ]{0,64}[/\\]src[/\\]")?;
        for m in path_re.find_iter(&bytes) {
            if let Some(c) = re.captures(&String::from_utf8_lossy(m.as_bytes()).replace('\\', "/"))
            {
                ix.versions.insert(c[1].into());
            }
        }
    }
    let pools: Vec<_> = ix
        .pool_vars
        .iter()
        .filter(|id| {
            ix.ty(&ix.nodes[id]).is_some_and(|n| {
                n.full
                    .starts_with("embassy_executor::_export::TaskPoolHolder<")
                    || n.full.starts_with("embassy_executor::raw::TaskPool<")
            })
        })
        .collect();
    if ix.headers.is_empty()
        && pools.is_empty()
        && ix.versions.is_empty()
        && !symbols.keys().any(|s| s.contains("embassy_executor"))
    {
        return Ok((None, 20));
    }
    let ram=obj.segments().filter(|seg|matches!(seg.flags(),object::SegmentFlags::Elf{p_flags} if p_flags & object::elf::PF_W != 0))
        .filter_map(|seg|Some((seg.address(),seg.address().checked_add(seg.size())?))).collect();
    let version = if ix.versions.len() == 1 {
        ix.versions.pop_first().unwrap()
    } else {
        "unknown".into()
    };
    let mut headers: BTreeSet<_> = ix
        .headers
        .iter()
        .filter_map(|id| layout::header(&ix, *id))
        .collect();
    let mut cat = Catalog {
        version,
        parser: VERSION,
        sha256: digest,
        notes: vec![],
        pools: vec![],
        ram,
        layout: if headers.len() == 1 {
            headers.pop_first()
        } else {
            None
        },
    };
    let mut status = 32;
    if cat.version != VERSION {
        status |= 1;
        cat.notes.push(format!(
            "Executor version: {}. Trying parser {VERSION} with layout checks.",
            cat.version
        ));
    }
    if obj.architecture() != object::Architecture::Arm || !obj.is_little_endian() || obj.is_64() {
        cat.layout = None;
        cat.notes
            .push("This decoder requires a little-endian ARM32 ELF.".into());
        return Ok((Some(cat), status | 2));
    }
    let mut seen = BTreeSet::new();
    for id in pools {
        let var = &ix.nodes[id];
        if let Some(p) = layout::pool(
            &ix,
            *id,
            symbols.get(var.symbol.as_str()).copied(),
            &cat.ram,
        ) {
            if seen.insert(p.address) {
                if !p.map.as_ref().is_some_and(|m| m.complete) {
                    status |= 2;
                    cat.notes
                        .push(format!("Await mapping incomplete for {}.", p.name));
                }
                cat.pools.push(p);
            }
        } else {
            status |= 2;
            cat.notes
                .push(format!("Layout unavailable for {}.", var.full));
        }
    }
    let legacy = regex::Regex::new(r"4POOL17h[0-9a-f]+E$")?;
    let extra = symbols
        .iter()
        .filter(|(n, (a, _))| {
            !seen.contains(a)
                && ((n.starts_with("_RN") && n.ends_with("4POOL"))
                    || (n.starts_with("_ZN") && legacy.is_match(n)))
        })
        .count();
    if extra > 0 {
        status |= 2;
        cat.notes.push(format!(
            "Could not verify {extra} additional POOL symbol(s)."
        ));
    }
    if seen.is_empty() || cat.layout.is_none() {
        status |= 2;
        cat.notes
            .push("Insufficient task pool or task header type information.".into());
    }
    Ok((Some(cat), status))
}
fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn valid_cache(path: &Path, marker: &str) -> Option<u8> {
    let old = fs::read(path).ok()?;
    let end = old.iter().position(|&b| b == b'\n')?;
    let (code, sum) = std::str::from_utf8(&old[..end])
        .ok()?
        .strip_prefix(marker)?
        .split_once(' ')?;
    let status = code.parse::<u8>().ok()?;
    ((32..=35).contains(&status) && hash(&old[end + 1..]) == sum).then_some(status)
}

fn write_script(path: &Path, body: &str, marker: &str, status: u8) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(temp, "{marker}{status} {}", hash(body.as_bytes()))?;
    temp.write_all(body.as_bytes())?;
    temp.flush()?;
    temp.persist(path)?;
    Ok(())
}

fn run(elf: &Path, out: &Path) -> Result<u8> {
    ensure!(
        out.extension()
            .and_then(|p| p.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("js")),
        "Choose a separate generated .js file"
    );
    let smart_path = out.with_extension("smartview.js");
    let panel_path = out.with_extension("panel.js");
    let source = elf.canonicalize()?;
    ensure!(
        panel_path.canonicalize().ok().as_ref() != Some(&source),
        "Choose a separate panel output path"
    );
    ensure!(
        smart_path.canonicalize().ok().as_ref() != Some(&source),
        "Choose a separate output path"
    );
    if let Ok(dst) = out.canonicalize() {
        ensure!(
            dst != source
                && !dst.ends_with("ozone/Embassy.js")
                && !dst.ends_with("ozone/Inactive.js"),
            "Refusing to overwrite an input script or ELF"
        );
    }
    let data = fs::read(&source).context("Cannot read the firmware ELF")?;
    let digest = hash(&data);
    // Recheck the path before accepting cached output or replacing an index.
    let unchanged = || -> Result<()> {
        ensure!(
            hash(&fs::read(elf)?) == digest,
            "ELF changed during analysis. Reload the finished build."
        );
        Ok(())
    };
    let implementation = hash(
        concat!(
            include_str!("main.rs"),
            include_str!("layout.rs"),
            include_str!("dwarf.rs"),
            include_str!("../Cargo.lock"),
            include_str!("../../ozone/Embassy.js")
        )
        .as_bytes(),
    );
    let marker = format!("// Embassy image {digest} {implementation} ");
    let smart_marker = format!("{marker}smartview ");
    let panel_marker = format!("{marker}panel ");
    if let Some(status) = valid_cache(out, &marker)
        && valid_cache(&smart_path, &smart_marker) == Some(status)
        && valid_cache(&panel_path, &panel_marker) == Some(status)
    {
        unchanged()?;
        return Ok(status + 64);
    }
    let (catalog, status) = inspect(&data, &digest)?;
    let Some(cat) = catalog else {
        unchanged()?;
        return Ok(status);
    };
    // Escape source paths for Ozone's embedded JS engine, including U+2028/U+2029.
    let mut json = String::new();
    for c in serde_json::to_string(&cat)?.chars() {
        if c.is_ascii() {
            json.push(c)
        } else {
            for u in c.encode_utf16(&mut [0; 2]) {
                use std::fmt::Write;
                write!(json, "\\u{u:04x}")?;
            }
        }
    }
    let body = PLUGIN.replacen("return null; // ELF_CATALOG", &format!("return {json};"), 1);
    ensure!(body != PLUGIN, "Missing ELF catalog insertion point");
    let smart_body = body.replace(
        "return false; } // SMARTVIEW_MODE",
        "return true; } // SMARTVIEW_MODE",
    );
    ensure!(body != smart_body, "Missing SmartView mode marker");
    unchanged()?;
    let panel_body = body.replace(
        "return false; } // PANEL_MODE",
        "return true; } // PANEL_MODE",
    );
    ensure!(body != panel_body, "Missing panel mode marker");
    write_script(&panel_path, &panel_body, &panel_marker, status)?;
    write_script(&smart_path, &smart_body, &smart_marker, status)?;
    write_script(out, &body, &marker, status)?;
    unchanged()?;
    Ok(status)
}
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    const USAGE: &str = "Usage: embassy-elf [--setup [PROJECT.jdebug]]\n       embassy-elf INPUT_ELF OUTPUT.js\n       embassy-elf --project-file PROJECT.jdebug OUTPUT.js\n       embassy-elf --project-open|--project-refresh PROJECT_DIR OUTPUT.js";
    if args.as_slice() == ["--help"] || args.as_slice() == ["-h"] {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let result = (|| {
        if args.is_empty() || args.first().is_some_and(|a| a == "--setup") {
            ensure!(args.len() <= 2, "{USAGE}");
            setup::open(args.get(1).map(std::path::PathBuf::from))?;
            return Ok(0);
        }
        if args.first().is_some_and(|a| a == "--project-file") {
            ensure!(args.len() == 3, "{USAGE}");
            return run(&project::firmware(Path::new(&args[1]))?, Path::new(&args[2]));
        }
        if args.first().is_some_and(|a| a == "--panel") {
            ensure!(
                args.len() == 3,
                "Usage: embassy-elf --panel PROJECT_PANEL.csv OZONE_PORT"
            );
            panel::open(
                Path::new(&args[1]),
                args[2].to_str().context("Invalid port")?.parse()?,
            )?;
            return Ok(0);
        }
        if args.first().is_some_and(|a| a == "--project-open" || a == "--project-refresh") {
            ensure!(args.len() == 3, "{USAGE}");
            return project::analyze(
                Path::new(&args[1]),
                Path::new(&args[2]),
                args[0] == "--project-open",
            );
        }
        if args.len() != 2 {
            bail!("{USAGE}")
        }
        run(Path::new(&args[0]), Path::new(&args[1]))
    })();
    match result {
        Ok(s) => ExitCode::from(s),
        Err(e) => {
            eprintln!("Embassy: {e:#}");
            ExitCode::FAILURE
        }
    }
}

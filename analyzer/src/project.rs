//! Resolve the program saved by the Ozone project wizard without executing its script.
use anyhow::{Context, Result, bail, ensure};
use eframe::egui;
use regex::Regex;
use std::{
    cell::Cell,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
};

fn projects(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("jdebug"))
            && path.is_file()
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn choose(paths: &[PathBuf]) -> Result<Option<PathBuf>> {
    let names: Vec<_> = paths
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let selected = Rc::new(Cell::new(None));
    let answer = selected.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([470., 300.]),
        ..Default::default()
    };
    eframe::run_simple_native("Select Ozone Project", options, move |ctx, _| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label("Multiple .jdebug files were found. Select the project open in Ozone.");
            if ui.button("Cancel").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, name) in names.iter().enumerate() {
                    if ui.button(name).clicked() {
                        answer.set(Some(i));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            });
        });
    })
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(selected.get().map(|i| paths[i].clone()))
}

// Only inspect the two entry points used to open the firmware. Comments, quoted
// strings and nested braces must not introduce phantom calls from other functions.
pub(crate) fn body<'a>(tokens: &'a [&'a str], name: &str) -> Result<&'a [&'a str]> {
    for (i, pair) in tokens.windows(2).enumerate() {
        if pair != [name, "("] {
            continue;
        }
        let mut start = i + 2;
        if tokens.get(start) == Some(&"void") {
            start += 1;
        }
        if tokens.get(start..start + 2) != Some(&[")", "{"]) {
            continue;
        }
        let mut depth = 1;
        for (end, token) in tokens.iter().enumerate().skip(start + 2) {
            match *token {
                "{" => depth += 1,
                "}" => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Ok(&tokens[start + 2..end]);
            }
        }
    }
    bail!("Missing or incomplete {name}() in the Ozone project")
}

pub(crate) fn tokens(script: &str) -> Result<Vec<&str>> {
    let lex = Regex::new(r#"(?s)/\*.*?\*/|//[^\r\n]*|"(?:\\.|[^"\\])*"|[\w]+|[^\s]"#)?;
    Ok(lex
        .find_iter(script.trim_start_matches('\u{feff}'))
        .map(|m| m.as_str())
        .filter(|s| !s.starts_with("//") && !s.starts_with("/*"))
        .collect())
}

pub(crate) fn resolve_path(dir: &Path, literal: &str) -> Result<PathBuf> {
    #[cfg(windows)]
    let normalized = literal.replace("\\\\", "\\");
    #[cfg(windows)]
    let literal = normalized.as_str();
    let path = if let Some(tail) = literal
        .strip_prefix("$(ProjectDir)/")
        .or_else(|| literal.strip_prefix("$(ProjectDir)\\"))
    {
        tail
    } else {
        literal
    };
    ensure!(
        !path.contains("$(") && !path.starts_with('$') && !path.starts_with('%'),
        "Unsupported path variable in {literal}"
    );
    Ok(dir.join(path))
}

pub(crate) fn firmware(project: &Path) -> Result<PathBuf> {
    let script = fs::read_to_string(project)?;
    let tokens = tokens(&script)?;
    let startup = body(&tokens, "OnProjectLoad")?;
    let mut functions = vec![startup];
    if startup
        .windows(3)
        .any(|w| w == ["EmbassyOpenFirmware", "(", ")"])
    {
        functions.push(body(&tokens, "EmbassyOpenFirmware")?);
    }
    let dir = project.parent().context("Missing project directory")?;
    let mut images = Vec::new();
    for function in functions {
        for (i, call) in function.windows(4).enumerate() {
            if call != ["File", ".", "Open", "("] {
                continue;
            }
            let literal = function
                .get(i + 4)
                .and_then(|t| t.strip_prefix('"'))
                .and_then(|t| t.strip_suffix('"'))
                .filter(|_| function.get(i + 5) == Some(&")"))
                .context("Dynamic File.Open arguments require an explicit ELF path")?;
            let path = resolve_path(dir, literal)?;
            let mut magic = [0; 4];
            let mut file =
                fs::File::open(&path).with_context(|| format!("Cannot open {}", path.display()))?;
            if file.read(&mut magic)? == 4 && magic == *b"\x7fELF" {
                let path = path.canonicalize()?;
                if !images.contains(&path) {
                    images.push(path);
                }
            }
        }
    }
    ensure!(
        images.len() == 1,
        "Expected one ELF in {}. Found {}. Use an explicit ELF for custom project scripts.",
        project.display(),
        images.len()
    );
    Ok(images.remove(0))
}

pub fn analyze(dir: &Path, out: &Path, opening: bool) -> Result<u8> {
    ensure!(
        out.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("js")),
        "Expected a generated .js output path"
    );
    let dir = dir.canonicalize()?;
    let paths = projects(&dir)?;
    // Each project/configuration uses its own generated-output path, just as the
    // indexed plugin does. Never inherit a previous project's choice on open.
    let binding = out.with_extension("project.json");
    let project = if opening {
        match fs::remove_file(&binding) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        match paths.as_slice() {
            [] => bail!("No .jdebug file in {}", dir.display()),
            [only] => only.clone(),
            _ => match choose(&paths)? {
                Some(path) => path,
                None => return Ok(21),
            },
        }
    } else {
        let stored: PathBuf = serde_json::from_slice(
            &fs::read(&binding).context("Reopen the Ozone project to select its .jdebug file")?,
        )?;
        ensure!(
            paths.contains(&stored),
            "The selected project moved. Reopen the project in Ozone."
        );
        stored
    };
    if opening {
        let parent = binding
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(&serde_json::to_vec(&project)?)?;
        tmp.persist(binding)?;
    }
    super::run(&firmware(&project)?, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wizard_paths_helpers_and_ambiguity() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let project = dir.join("demo.jdebug");
        let elf = dir.join("firm ware");
        fs::write(&elf, b"\x7fELF")?;
        fs::write(dir.join("other.axf"), b"\x7fELF")?;
        fs::write(dir.join("demo.jdebug.user"), "")?;
        let call = r#"File.Open("$(ProjectDir)/firm ware");"#;
        for script in [
            format!(
                r#"/* File.Open("bad"); */ void OnProjectLoad(void) {{ {call} }} void Other() {{ File.Open("other.axf"); }}"#
            ),
            format!(
                r#"int EmbassyOpenFirmware(void) {{ return {call} }} void OnProjectLoad() {{ EmbassyOpenFirmware(); }}"#
            ),
        ] {
            fs::write(&project, script)?;
            assert_eq!(firmware(&project)?, elf.canonicalize()?);
        }
        fs::write(
            &project,
            format!(r#"void OnProjectLoad() {{ {call} File.Open("other.axf"); }}"#),
        )?;
        assert!(firmware(&project).is_err());
        fs::write(&project, "void OnProjectLoad() { File.Open(variable); }")?;
        assert!(firmware(&project).is_err());
        assert_eq!(projects(dir)?, std::slice::from_ref(&project));
        fs::copy(&project, dir.join("second.JDEBUG"))?;
        assert_eq!(projects(dir)?.len(), 2);
        Ok(())
    }
}

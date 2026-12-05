//! Merge the Embassy template into an existing Ozone project, preserving the user's script.
use crate::project::{body, resolve_path, tokens};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const TEMPLATE: &str = include_str!("../../../examples/two-awaits/two-awaits.jdebug");
const MARKER: &str = "// Configured by Embassy Project Setup";
const EVENTS: &[&str] = &[
    "AfterProjectLoad",
    "BeforeTargetDownload",
    "AfterTargetHalt",
    "BeforeTargetResume",
    "AfterTargetDisconnect",
];

pub struct Plan {
    pub project: PathBuf,
    pub original: String,
    pub updated: String,
    pub firmware: String,
    pub hooks: Vec<String>,
    output: String,
    pub toolbar: usize,
}

fn offset(source: &str, token: &str) -> usize {
    token.as_ptr() as usize - source.as_ptr() as usize
}

fn path_text(path: &Path) -> Result<String> {
    let raw = path
        .to_str()
        .context("The path must be representable as UTF-8.")?;
    #[cfg(windows)]
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    #[cfg(windows)]
    let raw = raw
        .strip_prefix(r"UNC\")
        .map(|p| format!("//{p}"))
        .unwrap_or_else(|| raw.to_owned())
        .replace('\\', "/");
    ensure!(
        !raw.contains(['"', '$', '%']) && !raw.chars().any(char::is_control),
        "This path contains a character Ozone may expand or misinterpret: {}",
        path.display()
    );
    #[cfg(not(windows))]
    ensure!(
        !raw.contains('\\'),
        "A literal backslash in a Unix path cannot be used in Ozone."
    );
    Ok(raw.to_owned())
}

pub fn plugin_scripts(exe: &Path) -> Result<PathBuf> {
    exe.ancestors().skip(1).map(|p| p.join("ozone"))
        .find(|p| ["Embassy.js", "Inactive.js"].iter().all(|f| p.join(f).is_file()))
        .context("Cannot find ozone/Embassy.js and ozone/Inactive.js. Keep the extracted distribution together.")
}

fn firmware_call(source: &str, startup: &[&str]) -> Result<(Range<usize>, String)> {
    let mut calls = Vec::new();
    for (i, w) in startup.windows(4).enumerate() {
        if w != ["File", ".", "Open", "("] {
            continue;
        }
        let quoted = startup.get(i+4).filter(|s| s.starts_with('"') && s.ends_with('"'))
            .filter(|_| startup.get(i+5)==Some(&")"))
            .context("Setup needs a literal File.Open path in OnProjectLoad. This project opens a file dynamically.")?;
        let path = &quoted[1..quoted.len() - 1];
        if ["js", "svd", "c", "cpp", "h", "rs"].iter().any(|ext| {
            Path::new(path)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        }) {
            continue;
        }
        let end = offset(source, startup[i + 5]) + 1;
        calls.push((offset(source, w[0])..end, path.to_owned()));
    }
    ensure!(
        calls.len() == 1,
        "Expected one firmware File.Open in OnProjectLoad, found {}. The project has not been changed.",
        calls.len()
    );
    Ok(calls.remove(0))
}

impl Plan {
    pub fn read(
        project: &Path,
        exe: &Path,
        scripts: &Path,
        port: u16,
        position: Option<usize>,
    ) -> Result<Self> {
        ensure!(
            project
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("jdebug")),
            "Select a .jdebug project file."
        );
        let project = project
            .canonicalize()
            .context("Cannot locate the selected project")?;
        let name = path_text(Path::new(
            project.file_name().context("Missing project name")?,
        ))?;
        let original = fs::read_to_string(&project).context("Cannot read the project as UTF-8")?;
        let source = original.trim_start_matches('\u{feff}');
        let ts = tokens(source)?;
        ensure!(
            !source.lines().any(|s| s == MARKER),
            "Embassy is already configured in this project."
        );
        let reserved = tokens(TEMPLATE)?;
        ensure!(
            !ts.iter().any(|s| s.starts_with("Embassy")
                && (reserved.contains(s) || s.starts_with("EmbassyUser"))),
            "This project already contains Embassy integration or a conflicting Embassy function. No changes are needed for an already integrated project."
        );
        let (call, firmware) = firmware_call(source, body(&ts, "OnProjectLoad")?)?;
        resolve_path(
            project.parent().context("Missing project directory")?,
            &firmware,
        )?;
        let exe = path_text(exe)?;
        let scripts = path_text(scripts)?;
        let toolbar = position.unwrap_or_else(|| {
            ts.windows(4)
                .filter(|w| *w == ["Toolbar", ".", "AddCustomButton", "("])
                .count()
                + 1
        });
        ensure!(
            port > 0 && toolbar > 0,
            "Choose a positive port and toolbar position."
        );
        let (core, tail) = TEMPLATE
            .split_once("void OnProjectLoad(void) {")
            .context("Invalid setup template")?;
        let hooks_start = tail
            .find("void AfterProjectLoad(void)")
            .context("Missing template hooks")?;
        let mut handlers = tail[hooks_start..].to_owned();
        let mut edits = vec![(call.clone(), "EmbassyOpenFirmware()".to_owned())];
        let mut hooks = Vec::new();
        for &event in EVENTS {
            let mut existing = None;
            for (i, pair) in ts.windows(2).enumerate() {
                if pair != [event, "("] {
                    continue;
                }
                let rest = &ts[i + 2..];
                if !rest.starts_with(&["void", ")", "{"]) && !rest.starts_with(&[")", "{"]) {
                    continue;
                }
                ensure!(
                    i > 0 && ts[i - 1] == "void" && existing.is_none(),
                    "Unsupported or duplicate {event} declaration."
                );
                existing = Some(offset(source, pair[0]));
            }
            let mut prefix = String::new();
            if event == "AfterProjectLoad" {
                prefix = format!(
                    "\n  EmbassyEnabled = 1;\n  EmbassyUseAnalyzer = 1;\n  EmbassyPanelButtonPosition = {toolbar};"
                );
            }
            if let Some(i) = existing {
                let renamed = format!("EmbassyUser{event}");
                edits.push((i..i + event.len(), renamed.clone()));
                prefix.push_str(&format!("\n  {renamed}();"));
                hooks.push(event.to_owned());
            }
            let header = format!("void {event}(void) {{");
            handlers = handlers.replace(&header, &format!("{header}{prefix}"));
        }
        let project_arg = format!(r#"--project-file \"$(ProjectDir)/{name}\""#);
        let output = format!("target/ozone/{}", &crate::hash(name.as_bytes())[..16]);
        let core = core
            .replace(r#"--project-open \"$(ProjectDir)\""#, &project_arg)
            .replace(r#"--project-refresh \"$(ProjectDir)\""#, &project_arg)
            .replace("target/ozone", &output)
            .replace("19200\"", &format!("{port}\""))
            .replace(
                "$(ProjectDir)/../../analyzer/target/release/embassy-elf",
                &exe,
            )
            .replace("$(ProjectDir)/../../ozone", &scripts)
            .replace(
                r#"File.Open("$(ProjectDir)/target/thumbv7em-none-eabihf/debug/two-awaits")"#,
                &source[call],
            );
        let mut user = source.to_owned();
        edits.sort_by_key(|(range, _)| range.start);
        for (range, value) in edits.into_iter().rev() {
            user.replace_range(range, &value);
        }
        let newline = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let added = |text: &str| text.replace("\r\n", "\n").replace('\n', newline);
        let bom = if original.starts_with('\u{feff}') {
            "\u{feff}"
        } else {
            ""
        };
        let core = core.split_once('\n').context("Invalid template")?.1;
        let updated = format!(
            "{bom}{MARKER}{newline}{}{newline}{user}{newline}{}",
            added(core),
            added(&handlers)
        );
        Ok(Self {
            project,
            original,
            updated,
            firmware,
            hooks,
            output,
            toolbar,
        })
    }

    pub fn apply(&self) -> Result<PathBuf> {
        let dir = self.project.parent().context("Missing project directory")?;
        // Hold a separate lock across the replacement. Windows can reject replacing
        // an existing file while the destination itself has an open handle.
        let cache = dir.join(&self.output);
        fs::create_dir_all(&cache)?;
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(cache.join("setup.lock"))
            .context("Cannot open the setup lock")?;
        lock.try_lock()
            .context("Project is busy. Reopen the preview and retry.")?;
        let current =
            fs::read_to_string(&self.project).context("Cannot reread the selected project")?;
        ensure!(
            current == self.original,
            "The project changed after preview. Select it again to review its current contents."
        );
        let permissions = fs::metadata(&self.project)?.permissions();
        ensure!(!permissions.readonly(), "This project is read-only.");
        let mut update = NamedTempFile::new_in(dir)?;
        update.write_all(self.updated.as_bytes())?;
        update.as_file().set_permissions(permissions)?;
        update.as_file().sync_all()?;
        let mut backup = NamedTempFile::new_in(dir)?;
        backup.write_all(current.as_bytes())?;
        backup.as_file().sync_all()?;
        for n in 0.. {
            let ext = if n == 0 {
                "jdebug.embassy.bak".into()
            } else {
                format!("jdebug.embassy.bak.{n}")
            };
            let path = self.project.with_extension(ext);
            match backup.persist_noclobber(&path) {
                Ok(_) => {
                    ensure!(
                        fs::read(&self.project)? == current.as_bytes(),
                        "The project changed while applying. Select it again to review its current contents."
                    );
                    update.persist(&self.project).with_context(|| {
                        format!(
                            "Could not replace the project. Original saved at {}",
                            path.display()
                        )
                    })?;
                    return Ok(path);
                }
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => backup = e.file,
                Err(e) => return Err(e.error.into()),
            }
        }
        bail!("Cannot allocate a backup filename")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIZARD: &str = r#"// File.Open("ignored.elf");
void OnProjectLoad(void) {
  Project.SetDevice("STM32F407VG");
  File.Open ("$(ProjectDir)/my firmware");
}
void AfterTargetHalt (void) { Util.Log("Existing halt"); return; }
void AfterTargetReset(void) { Util.Log("Original reset"); }
"#;

    #[test]
    fn preview_merge_backup_and_idempotence() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().join("my robot.jdebug");
        let elf = tmp.path().join("my firmware");
        fs::write(&elf, b"\x7fELF")?;
        let original = format!("\u{feff}{}", WIZARD.replace('\n', "\r\n"));
        fs::write(&project, &original)?;
        fs::write(tmp.path().join("another.jdebug"), "void OnProjectLoad() {}")?;
        let plan = Plan::read(
            &project,
            Path::new("bin/embassy-elf"),
            Path::new("my tools/ozone"),
            19306,
            Some(4),
        )?;
        assert_eq!(fs::read_to_string(&project)?, original);
        assert_eq!(plan.hooks, ["AfterTargetHalt"]);
        let output = &plan.updated;
        assert!(output.starts_with('\u{feff}'));
        assert!(!output.replace("\r\n", "").contains('\n'));
        assert!(output.contains("EmbassyPanelButtonPosition = 4"));
        assert!(output.contains("19306\""));
        assert!(!output.contains("--project-open"));
        assert!(output.contains(r#"--project-file \"$(ProjectDir)/my robot.jdebug\""#));
        assert_eq!(output.matches("$(ProjectDir)/my firmware").count(), 1);
        assert_eq!(output.matches("Util.Log(\"Original reset\")").count(), 1);
        assert_eq!(output.matches("EmbassyUserAfterTargetHalt();").count(), 1);
        assert!(output.contains("my tools/ozone/Inactive.js"));
        let backup = plan.apply()?;
        assert_eq!(fs::read_to_string(&backup)?, original);
        assert_eq!(fs::read_to_string(&project)?, plan.updated);
        assert_eq!(crate::project::firmware(&project)?, elf.canonicalize()?);
        assert!(
            Plan::read(
                &project,
                Path::new("exec"),
                Path::new("scripts"),
                19200,
                None
            )
            .err()
            .unwrap()
            .to_string()
            .contains("already configured")
        );
        Ok(())
    }

    #[test]
    fn preserves_changed_file_and_prior_backup() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().join("original.jdebug");
        fs::write(&project, WIZARD)?;
        let plan = Plan::read(
            &project,
            Path::new("exec"),
            Path::new("scripts"),
            19200,
            None,
        )?;
        fs::write(&project, "changed in editor")?;
        assert!(plan.apply().is_err());
        assert_eq!(fs::read_to_string(&project)?, "changed in editor");
        fs::write(&project, WIZARD)?;
        let first = project.with_extension("jdebug.embassy.bak");
        fs::write(&first, "old backup")?;
        assert_ne!(plan.apply()?, first);
        assert_eq!(fs::read_to_string(first)?, "old backup");
        fs::write(
            &project,
            WIZARD.replace("File.Open (", r#"File.Open("other.elf"); File.Open ("#),
        )?;
        assert!(
            Plan::read(
                &project,
                Path::new("exec"),
                Path::new("scripts"),
                19200,
                None
            )
            .is_err()
        );
        Ok(())
    }
}

//! Ozone launches this viewer with the export path belonging to the active project.
use anyhow::{Context, Result, ensure};
use eframe::egui;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Row {
    depth: usize,
    name: String,
    active: String,
    caller: String,
    signal: String,
}

struct Snapshot {
    tasks: Vec<(String, Vec<Row>)>,
    status: String,
}

fn snapshot(bytes: &[u8]) -> Result<Snapshot> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(bytes);
    let mut table = String::new();
    let mut tasks: Vec<(String, Vec<Row>)> = Vec::new();
    let mut diagnostics = Vec::new();
    let mut found = false;
    for record in reader.records() {
        let r = record?;
        let first = r.get(0).unwrap_or("");
        if r.len() == 1
            && let Some(name) = first.strip_prefix("#Table: ")
        {
            table = name.to_owned();
        } else if table == "Embassy wait details" {
            if first == "Task instance" && r.get(1) == Some("Level") {
                found = true;
                continue;
            }
            ensure!(r.len() == 6, "Incomplete Embassy wait row");
            let row = Row {
                depth: r[1].parse()?,
                name: r[2].into(),
                active: r[3].into(),
                caller: r[4].into(),
                signal: r[5].into(),
            };
            if let Some((_, rows)) = tasks.iter_mut().find(|(task, _)| task == first) {
                rows.push(row);
            } else {
                tasks.push((first.to_owned(), vec![row]));
            }
        } else if table == "Embassy diagnostics"
            && first != "Status"
            && !first.starts_with("Executor:")
        {
            diagnostics.push(first.to_owned());
        }
    }
    ensure!(found, "Ozone did not export the Embassy wait table");
    let status = if tasks.is_empty() && diagnostics.is_empty() {
        "No spawned tasks at this stop.".to_owned()
    } else {
        diagnostics.join("\n")
    };
    Ok(Snapshot { tasks, status })
}

fn source(site: &str) -> bool {
    !site.chars().any(|c| c.is_control() || c == '"')
        && !site.contains("$(")
        && site.rsplit_once(':').is_some_and(|(file, line)| {
            !file.is_empty() && line.parse::<u32>().is_ok_and(|n| n > 0)
        })
}

struct Panel {
    _lock: File,
    csv: PathBuf,
    stream: TcpStream,
    events: Receiver<String>,
    owner: u32,
    revision: u32,
    data: Snapshot,
    selected: Option<String>,
    collapsed: BTreeSet<usize>,
    deadline: Option<Instant>,
    pending_site: Option<(u32, String)>,
    close: bool,
}

impl Panel {
    fn request(&mut self, operation: &str) -> Result<()> {
        writeln!(self.stream, "Script.Exec(\"{operation}\",{});", self.owner)?;
        self.deadline = Some(Instant::now() + Duration::from_secs(6));
        Ok(())
    }

    fn clear(&mut self, message: &str) {
        self.revision = 0;
        self.pending_site = None;
        self.data.tasks.clear();
        self.data.status = message.to_owned();
    }

    fn jump(&mut self, site: &str) -> Result<()> {
        ensure!(
            self.revision != 0 && source(site),
            "Refresh the stopped task before navigating."
        );
        self.pending_site = Some((self.revision, site.replace('\\', "/")));
        writeln!(
            self.stream,
            "Script.Exec(\"EmbassyPanelJump\",{},{})",
            self.owner, self.revision
        )?;
        Ok(())
    }

    fn event(&mut self, line: &str, ctx: &egui::Context) -> Result<()> {
        if let Some(text) = line.strip_prefix("Embassy panel snapshot ") {
            let rev = u32::from_str_radix(
                text.trim()
                    .trim_start_matches("0x")
                    .trim_start_matches("0X"),
                16,
            )?;
            self.deadline = None;
            let data =
                snapshot(&fs::read(&self.csv).context("Missing export for this Ozone project")?)?;
            self.data = data;
            self.revision = rev;
            if !self
                .data
                .tasks
                .iter()
                .any(|(name, _)| Some(name) == self.selected.as_ref())
            {
                self.selected = self.data.tasks.first().map(|(name, _)| name.clone());
            }
            self.collapsed.clear();
        } else if let Some(owner) = line.strip_prefix("Embassy panel go ") {
            if let Some((revision, site)) = self.pending_site.take()
                && revision == self.revision
                && u32::from_str_radix(owner.trim().trim_start_matches("0x"), 16)? == self.owner
                && source(&site)
            {
                writeln!(self.stream, "Show.Source(\"{site}\");")?;
            }
        } else if line == "Embassy panel stale location" {
            self.pending_site = None;
            self.request("EmbassyPanelExport")?;
        } else if line == "Embassy panel focus" {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        } else if line == "Embassy panel halted" {
            self.clear("Reading tasks from Ozone…");
            self.request("EmbassyPanelExport")?;
        } else if line == "Embassy panel export failed" {
            self.deadline = None;
            self.clear("Could not read the Embassy task snapshot. See the Ozone console.");
        } else if line == "Embassy panel running" || line == "Embassy panel disconnected" {
            self.deadline = None;
            self.clear("Connect and halt the target to inspect tasks.");
        } else if line == "Embassy panel closed"
            || (line.starts_with("File.Open (") && line.to_ascii_lowercase().contains(".jdebug\""))
        {
            self.close = true;
        } else if line.starts_with("Show.Source (") && line.contains("No source info") {
            self.data.status =
                "Ozone could not open this location. Refresh the task or check the source path."
                    .into();
        }
        Ok(())
    }

    fn cell(ui: &mut egui::Ui, text: &str) -> bool {
        if source(text) {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .color(ui.visuals().hyperlink_color)
                        .underline(),
                )
                .sense(egui::Sense::click()),
            )
            .on_hover_text("Double-click to open in Ozone")
            .double_clicked()
        } else {
            ui.label(text);
            false
        }
    }
}

impl eframe::App for Panel {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        loop {
            match self.events.try_recv() {
                Ok(line) => {
                    if let Err(e) = self.event(&line, ctx) {
                        self.clear(&e.to_string());
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.close = true;
                    break;
                }
            }
        }
        if self.close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.deadline.is_some_and(|t| Instant::now() > t) {
            self.deadline = None;
            self.clear("The project did not return a snapshot. Open Embassy Tasks from the active Embassy project.");
        }
        egui::TopBottomPanel::top("controls").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.deadline.is_none(), egui::Button::new("Refresh"))
                    .clicked()
                    && let Err(e) = self.request("EmbassyPanelExport")
                {
                    self.clear(&e.to_string());
                }
                ui.label("Double-click a source location to open it in Ozone.");
            });
        });
        egui::SidePanel::left("tasks")
            .resizable(true)
            .min_width(170.)
            .default_width(190.)
            .show(ctx, |ui| {
                ui.heading("Tasks");
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (name, _) in &self.data.tasks {
                        if ui
                            .selectable_label(self.selected.as_ref() == Some(name), name)
                            .clicked()
                        {
                            self.selected = Some(name.clone());
                            self.collapsed.clear();
                        }
                    }
                });
            });
        let mut jump = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            if !self.data.status.is_empty() {
                ui.label(&self.data.status);
            }
            if let Some((name, rows)) = self
                .data
                .tasks
                .iter()
                .find(|(n, _)| Some(n) == self.selected.as_ref())
            {
                ui.heading(name);
                egui::ScrollArea::both().show(ui, |ui| {
                    egui::Grid::new("chain")
                        .striped(true)
                        .spacing([14., 7.])
                        .show(ui, |ui| {
                            for header in
                                ["Future / Branch", "Active await", "Awaited from", "Signal"]
                            {
                                ui.strong(header);
                            }
                            ui.end_row();
                            let mut hidden = None;
                            for (i, row) in rows.iter().enumerate() {
                                if hidden.is_some_and(|depth| row.depth > depth) {
                                    continue;
                                }
                                hidden = None;
                                let has_children =
                                    rows.get(i + 1).is_some_and(|r| r.depth > row.depth);
                                ui.horizontal(|ui| {
                                    ui.add_space(12. * row.depth as f32);
                                    if has_children
                                        && ui
                                            .small_button(if self.collapsed.contains(&i) {
                                                "+"
                                            } else {
                                                "−"
                                            })
                                            .clicked()
                                        && !self.collapsed.remove(&i)
                                    {
                                        self.collapsed.insert(i);
                                    }
                                    ui.label(&row.name);
                                });
                                if self.collapsed.contains(&i) {
                                    hidden = Some(row.depth);
                                }
                                if Self::cell(ui, &row.active) {
                                    jump = Some(row.active.clone());
                                }
                                if Self::cell(ui, &row.caller) {
                                    jump = Some(row.caller.clone());
                                }
                                ui.label(&row.signal);
                                ui.end_row();
                            }
                        });
                });
            }
        });
        if let Some(site) = jump
            && let Err(e) = self.jump(&site)
        {
            self.clear(&e.to_string());
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        if self.close {
            return;
        }
        let _ = writeln!(
            self.stream,
            "Script.Exec(\"EmbassyPanelEnd\",{});",
            self.owner
        );
    }
}

pub fn open(csv: &Path, port: u16) -> Result<()> {
    let dir = csv.parent().context("Missing project output directory")?;
    fs::create_dir_all(dir)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(csv.with_extension("panel-lock"))?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(std::fs::TryLockError::WouldBlock) => return Ok(()),
        Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
    }
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    // Require an explicit, one-shot authorization from the active project's
    // toolbar before creating a desktop window or reading a previous export.
    use std::hash::{BuildHasher, RandomState};
    let owner = ((RandomState::new().hash_one(std::process::id()) & 0x7fff_fffe) + 1) as u32;
    let mut reader = BufReader::new(stream.try_clone()?);
    writeln!(stream, "Script.Exec(\"EmbassyPanelBind\",{owner});")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut line = String::new();
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .context("The active project did not authorize Embassy Tasks")?;
        reader
            .get_ref()
            .set_read_timeout(Some(remaining.max(Duration::from_millis(1))))?;
        line.clear();
        ensure!(
            reader.read_line(&mut line)? > 0,
            "Ozone disconnected during panel startup"
        );
        if let Some(value) = line.trim_end().strip_prefix("Embassy panel bound ")
            && u32::from_str_radix(value.trim_start_matches("0x"), 16)? == owner
        {
            break;
        }
    }
    reader.get_ref().set_read_timeout(None)?;
    let (tx, events) = mpsc::channel();
    let defaults = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([850., 370.])
            .with_min_inner_size([480., 200.]),
        ..Default::default()
    };
    let csv = csv.to_owned();
    eframe::run_native(
        "Embassy Tasks",
        defaults,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                for line in reader.lines().map_while(Result::ok) {
                    if !line.starts_with("Embassy panel ")
                        && !line.starts_with("File.Open (")
                        && !line.starts_with("Show.Source (")
                    {
                        continue;
                    }
                    if tx.send(line).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
            let panel = Panel {
                _lock: lock,
                csv,
                stream,
                events,
                owner,
                revision: 0,
                selected: None,
                close: false,
                collapsed: BTreeSet::new(),
                deadline: Some(Instant::now() + Duration::from_secs(6)),
                pending_site: None,
                data: Snapshot {
                    tasks: vec![],
                    status: "Reading tasks from Ozone…".into(),
                },
            };
            Ok(Box::new(panel))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_source_cells_from_the_detail_table_only() {
        let data = b"#Table: Embassy tasks\nTask,Task header,Executor,Scheduler state,Saved await site\nroot,0x10,0x20,Queued,app.rs:9\n\n#Table: Embassy wait details\nTask instance,Level,Future,Active await,Awaited from,Signal\nroot,0,root,app.rs:9,,\nroot,1,child,\"lib,one.rs:3\",app.rs:9,0x40\n";
        let parsed = snapshot(data).unwrap();
        assert_eq!(parsed.tasks.len(), 1);
        let child = &parsed.tasks[0].1[1];
        assert_eq!(child.depth, 1);
        assert_eq!(child.active, "lib,one.rs:3");
        assert_eq!(child.caller, "app.rs:9");
        assert!(snapshot(b"#Table: Tasks\nTask\n").is_err());
    }

    #[test]
    fn only_source_descriptors_can_be_sent_to_ozone() {
        assert!(source("C:/my project/src/lib.rs:42"));
        for bad in [
            "No saved await",
            "src.rs:0",
            "a\"b.rs:4",
            "$(ProjectDir)/x.rs:3",
            "x\ny.rs:2",
        ] {
            assert!(!source(bad));
        }
    }
}

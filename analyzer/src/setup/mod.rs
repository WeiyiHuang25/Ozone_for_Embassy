//! Desktop entry point for configuring an existing Ozone project.
mod edit;
use anyhow::Result;
use edit::Plan;
use eframe::egui;
use egui_file_dialog::FileDialog;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

struct Setup {
    dialog: FileDialog,
    exe: PathBuf,
    project: Option<PathBuf>,
    plan: Option<Plan>,
    port: u16,
    toolbar: usize,
    status: String,
}

impl Setup {
    fn preview(&mut self, path: PathBuf, toolbar: Option<usize>) {
        self.project = Some(path.clone());
        self.plan = None;
        match edit::plugin_scripts(&self.exe)
            .and_then(|scripts| Plan::read(&path, &self.exe, &scripts, self.port, toolbar))
        {
            Ok(plan) => {
                self.toolbar = plan.toolbar;
                self.plan = Some(plan);
                self.status.clear();
            }
            Err(e) => self.status = format!("{e:#}"),
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.);
        ui.heading("Embassy Project Setup");
        ui.label("Choose an existing Ozone project to enable Embassy task inspection.");
        ui.add_space(10.);
        if ui.button("Select Ozone Project…").clicked() {
            self.dialog.pick_file();
        }
        if let Some(path) = &self.project {
            ui.label(path.display().to_string());
        }
        ui.separator();
        if let Some(plan) = &self.plan {
            ui.strong("Review changes");
            egui::Grid::new("summary")
                .num_columns(2)
                .spacing([18., 5.])
                .show(ui, |ui| {
                    ui.label("Firmware");
                    ui.monospace(&plan.firmware);
                    ui.end_row();
                    ui.label("Existing callbacks");
                    if plan.hooks.is_empty() {
                        ui.label("None to merge");
                    } else {
                        ui.label(plan.hooks.join(", "));
                    }
                    ui.end_row();
                });
            ui.label("Setup adds the Embassy project hooks and saves a backup next to the original file.");
            let mut changed = false;
            ui.collapsing("Ozone settings", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Automation port");
                    changed |= ui
                        .add(egui::DragValue::new(&mut self.port).range(1..=u16::MAX))
                        .changed();
                    ui.label("Custom toolbar position");
                    changed |= ui
                        .add(egui::DragValue::new(&mut self.toolbar).range(1..=i32::MAX as usize))
                        .changed();
                });
            });
            ui.collapsing("Preview updated project file", |ui| {
                egui::ScrollArea::both().max_height(200.).show(ui, |ui| {
                    ui.monospace(&plan.updated);
                });
            });
            ui.add_space(10.);
            if changed {
                self.preview(plan.project.clone(), Some(self.toolbar));
            } else if ui.button("Apply to Project").clicked() {
                self.status = match plan.apply() {
                    Ok(backup) => format!(
                        "Configured. Reopen the project in Ozone.\nBackup: {}",
                        backup.display()
                    ),
                    Err(error) => format!("{error:#}"),
                };
                self.plan = None;
            }
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }
}

impl eframe::App for Setup {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone())) {
            self.preview(path, None);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.controls(ui));
        });
        self.dialog.update(ctx);
        if let Some(path) = self.dialog.take_picked() {
            self.preview(path, None);
        }
    }
}

pub fn open(project: Option<PathBuf>) -> Result<()> {
    let exe = std::env::current_exe()?;
    let dialog = FileDialog::new()
        .add_file_filter(
            "Ozone projects",
            Arc::new(|p: &Path| {
                p.extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("jdebug"))
            }),
        )
        .default_file_filter("Ozone projects");
    let mut app = Setup {
        dialog,
        exe,
        project: None,
        plan: None,
        port: 19200,
        toolbar: 1,
        status: String::new(),
    };
    if let Some(path) = project {
        app.preview(path, None);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([820., 540.])
            .with_min_inner_size([560., 440.]),
        ..Default::default()
    };
    eframe::run_native(
        "Embassy Project Setup",
        options,
        Box::new(move |_| Ok(Box::new(app))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

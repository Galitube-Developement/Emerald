//! One Markdown file opened from the file manager (double-click, "Open with"), outside any
//! vault. It gets its own small window and process: the file is read and saved in place, and
//! nothing else is touched. No vault is added to the list, nothing syncs, the AI connection
//! doesn't see it, and the running Emerald (if any) is left alone.
use super::*;

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Read,
    Split,
    Edit,
}

struct FileView {
    path: PathBuf,
    text: String,
    /// The text as last read from or written to disk.
    saved: String,
    /// The file's modified time when it was last read or written, to notice other programs.
    stamp: Option<SystemTime>,
    mode: Mode,
    cache: CommonMarkCache,
    last_edit: Option<Instant>,
    last_check: Instant,
    error: Option<String>,
    light: Option<(bool, m3::Accent)>,
    prefs: Prefs,
    focus_editor: bool,
}

fn modified(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The file a start was asked to open, if `arg` names one (a path, or a file:// URL from a
/// Linux file manager). emerald:// links and folders are not files.
pub fn file_arg(arg: &str) -> Option<PathBuf> {
    if arg.starts_with("emerald:") {
        return None;
    }
    let path = match arg.strip_prefix("file://") {
        Some(rest) => {
            // file:///home/a%20b/x.md, or file://localhost/...
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            let decoded = percent_decode(rest);
            #[cfg(windows)]
            let decoded = decoded.strip_prefix('/').map(str::to_owned).unwrap_or(decoded);
            PathBuf::from(decoded)
        }
        None => PathBuf::from(arg),
    };
    path.is_file().then(|| std::path::absolute(&path).unwrap_or(path))
}
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Show `path` in its own window until it is closed.
pub fn run(path: PathBuf) -> eframe::Result<()> {
    let text = fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned());
    let (text, error) = match text {
        Ok(t) => (t, None),
        Err(e) => (String::new(), Some(format!("Couldn't read the file: {e}"))),
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: shell::viewport().with_inner_size([860., 680.]).with_title(format!("{name} – Emerald")),
        vsync: VSYNC,
        #[cfg(windows)]
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    let stamp = modified(&path);
    eframe::run_native(
        "Emerald file",
        options,
        Box::new(move |cc| {
            fonts(&cc.egui_ctx);
            Ok(Box::new(FileView {
                path,
                saved: text.clone(),
                text,
                stamp,
                mode: Mode::Read,
                cache: CommonMarkCache::default(),
                last_edit: None,
                last_check: Instant::now(),
                error,
                light: None,
                prefs: load_json(prefs_file()),
                focus_editor: false,
            }))
        }),
    )
}

impl FileView {
    fn dirty(&self) -> bool {
        self.text != self.saved
    }
    fn save(&mut self) {
        if !self.dirty() {
            return;
        }
        match atomic(&self.path, self.text.as_bytes()) {
            Ok(()) => {
                self.saved = self.text.clone();
                self.stamp = modified(&self.path);
                self.error = None;
            }
            Err(e) => self.error = Some(format!("Couldn't save: {e}")),
        }
    }
    /// Pick up changes another program made, unless there are unsaved edits here.
    fn check_outside(&mut self) {
        if self.last_check.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_check = Instant::now();
        let now = modified(&self.path);
        if now == self.stamp || now.is_none() {
            return;
        }
        if self.dirty() {
            self.error = Some("Another program changed this file. Saving here keeps your version.".into());
            self.stamp = now;
            return;
        }
        if let Ok(b) = fs::read(&self.path) {
            self.text = String::from_utf8_lossy(&b).into_owned();
            self.saved = self.text.clone();
            self.stamp = now;
        }
    }
    fn set_mode(&mut self, m: Mode) {
        if m != Mode::Read && self.mode == Mode::Read {
            self.focus_editor = true;
        }
        self.mode = m;
    }
    fn preview(&mut self, ui: &mut egui::Ui) {
        reading_style(ui);
        let md = wiki_to_md(&strip_block_ids(strip_front_matter(&self.text)));
        // [[links]] become emerald: links in the preview. Catch them here, or the system
        // would hand them to Emerald's emerald:// handler.
        let targets = unique_raw_links(&self.text);
        for t in &targets {
            self.cache.add_link_hook(format!("emerald:{t}"));
        }
        let clicked = show_markdown(ui, &mut self.cache, &md, true);
        for t in targets {
            if self.cache.get_link_hook(&format!("emerald:{t}")) == Some(true) {
                self.follow(&t);
            }
        }
        if let Some(k) = clicked {
            let body = self.text.len() - strip_front_matter(&self.text).len();
            if let Some(at) = emerald::markdown::task_marks(&self.text[body..]).get(k).map(|a| body + a) {
                let mark = if self.text.as_bytes()[at] == b' ' { "x" } else { " " };
                self.text.replace_range(at..at + 1, mark);
                self.last_edit = Some(Instant::now());
            }
        }
    }
    /// A [[link]] in the preview: open the file it names next to this one, in its own window.
    fn follow(&mut self, raw: &str) {
        let dir = self.path.parent().map(Path::to_path_buf).unwrap_or_default();
        let file = match attachment(raw) {
            Some(f) => dir.join(f),
            None => match split_target(raw).0 {
                Some(n) => dir.join(note_name(&n)),
                None => return,
            },
        };
        if !file.is_file() {
            self.error = Some(format!("There's no file {} next to this one.", file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        } else if attachment(raw).is_some() {
            open_file(&file);
        } else if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg(&file).spawn();
        }
    }
    fn editor(&mut self, ui: &mut egui::Ui) {
        let before = self.text.clone();
        let eid = ui.make_persistent_id("fileeditor");
        let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| markdown_galley(ui, text, wrap);
        let out = egui::TextEdit::multiline(&mut self.text)
            .id(eid)
            .layouter(&mut layouter)
            .frame(false)
            .lock_focus(true)
            .desired_width(f32::INFINITY)
            .desired_rows(24)
            .show(ui);
        if self.focus_editor {
            out.response.request_focus();
            self.focus_editor = false;
        }
        if self.text != before {
            self.last_edit = Some(Instant::now());
            if let Some(c) = out.cursor_range {
                let at = out.galley.pos_from_cursor(&c.primary).translate(out.galley_pos.to_vec2());
                ui.scroll_to_rect(at.expand2(Vec2::new(0., EDITOR_SIZE * 2.)), None);
            }
        }
    }
}

impl eframe::App for FileView {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let light = match self.prefs.theme {
            ThemePref::Light => true,
            ThemePref::Dark => false,
            ThemePref::System => ctx.system_theme() == Some(egui::Theme::Light),
        };
        if self.light != Some((light, self.prefs.accent)) {
            apply_theme(ctx, light, self.prefs.accent);
            self.light = Some((light, self.prefs.accent));
        }
        let p = pal();
        self.check_outside();
        // Save once typing pauses, on Ctrl+S, and when the window closes.
        let save_now = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        if save_now || ctx.input(|i| i.viewport().close_requested()) || self.last_edit.is_some_and(|t| t.elapsed() > Duration::from_millis(800)) {
            self.save();
            self.last_edit = None;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::E)) {
            self.set_mode(if self.mode == Mode::Read { Mode::Split } else { Mode::Read });
        }
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let title = format!("{name}{} – Emerald", if self.dirty() { " ●" } else { "" });
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        egui::TopBottomPanel::top("filebar").frame(egui::Frame::new().fill(p.side).inner_margin(egui::Margin::symmetric(12, 8))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&name).strong().color(p.text));
                let folder = self.path.parent().map(|d| plain_path(d).display().to_string()).unwrap_or_default();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut m = self.mode;
                    // Right to left: the last option shows first.
                    ui.allocate_ui(Vec2::new(210., 28.), |ui| segmented_fill(ui, &mut m, &[(Mode::Edit, "Edit"), (Mode::Split, "Split"), (Mode::Read, "Read")]));
                    if m != self.mode {
                        self.set_mode(m);
                    }
                    if ui.add(egui::Button::new(muted("Show in folder")).frame(false)).clicked() {
                        reveal(&self.path);
                    }
                    ui.add(egui::Label::new(muted(folder.clone())).truncate()).on_hover_text(folder);
                });
            });
        });
        if let Some(e) = self.error.clone() {
            egui::TopBottomPanel::bottom("fileerr").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(e).color(p.red));
                    if ui.small_button("OK").clicked() {
                        self.error = None;
                    }
                });
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(20, 12))).show(ctx, |ui| match self.mode {
            Mode::Read => {
                egui::ScrollArea::vertical().id_salt("fileread").auto_shrink([false, false]).show(ui, |ui| centered(ui, 760., |ui| self.preview(ui)));
            }
            Mode::Edit => {
                egui::ScrollArea::vertical().id_salt("fileedit").auto_shrink([false, false]).show(ui, |ui| centered(ui, 760., |ui| self.editor(ui)));
            }
            Mode::Split => {
                ui.columns(2, |cols| {
                    egui::ScrollArea::vertical().id_salt("fileedit").auto_shrink([false, false]).show(&mut cols[0], |ui| self.editor(ui));
                    egui::ScrollArea::vertical().id_salt("fileread").auto_shrink([false, false]).show(&mut cols[1], |ui| self.preview(ui));
                });
            }
        });
        hand_over_clickables(ctx);
        // Look for outside changes now and then, and save after a pause, without input.
        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_urls_are_decoded() {
        assert_eq!(percent_decode("/home/a%20b/x.md"), "/home/a b/x.md");
        assert_eq!(percent_decode("/x%2"), "/x%2");
        assert_eq!(file_arg("emerald://pair?x"), None);
    }
}

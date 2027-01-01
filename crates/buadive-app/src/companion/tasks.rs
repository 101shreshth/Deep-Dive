//! The library is opened only by explicit task commands or the Saved tasks page.
use super::*;
use buadive_core::saved_task::Command;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub(super) static BOOKMARK: Icon = Icon {
    name: "saved-task", view: 16.,
    body: r#"<path d="M3 1h10v14h-2v-1H9v-2H7v2H5v1H3z M5 3v9h1v-2h4v2h1V3z" fill="currentColor"/>"#,
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
struct Task {
    name: String,
    instructions: String,
}

fn key(s: &str) -> String {
    s.trim().trim_end_matches(['.', '?', '!']).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn read(path: &Path) -> anyhow::Result<Vec<Task>> {
    let tasks: Vec<Task> = match std::fs::read(path) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    let mut names = std::collections::HashSet::new();
    for t in &tasks {
        anyhow::ensure!(!key(&t.name).is_empty() && !t.instructions.trim().is_empty()
            && names.insert(key(&t.name)), "Empty or duplicate saved task");
    }
    Ok(tasks)
}

fn write(path: &Path, tasks: &[Task]) -> anyhow::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o600); }
    let mut file = opts.open(&tmp)?;
    let result = (|| -> anyhow::Result<()> {
        file.write_all(&serde_json::to_vec_pretty(tasks)?)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() { let _ = std::fs::remove_file(tmp); }
    result
}

#[derive(Default)]
pub(super) struct Library {
    path: Option<PathBuf>,
    items: Option<Vec<Task>>,
    editor: Option<Editor>,
    deleting: Option<usize>,
    note: String,
}

struct Editor {
    index: Option<usize>,
    name: TextEdit,
    instructions: TextEdit,
}

impl Library {
    fn load(&mut self) -> bool {
        if self.items.is_none() {
            match self.path.as_deref().map(read).transpose() {
                Ok(items) => { self.items = Some(items.unwrap_or_default()); self.note.clear(); }
                Err(e) => { self.note = format!("Could not read saved tasks. {e}"); return false; }
            }
        }
        true
    }

    fn commit(&mut self, items: Vec<Task>) -> bool {
        if let Some(path) = &self.path {
            if let Err(e) = write(path, &items) {
                self.note = format!("Changes could not be saved. {e}");
                return false;
            }
        }
        self.items = Some(items);
        self.editor = None;
        self.deleting = None;
        true
    }

    fn draft(&mut self, index: Option<usize>, name: &str, instructions: &str) {
        self.note.clear();
        self.deleting = None;
        self.editor = Some(Editor { index, name: TextEdit::new(name), instructions: TextEdit::new(instructions) });
    }

    fn save(&mut self) {
        let Some(edit) = &self.editor else { return };
        let name = edit.name.text.trim().to_owned();
        let instructions = edit.instructions.text.trim().to_owned();
        let id = key(&name);
        if id.is_empty() || instructions.is_empty() || name.chars().count() > 80 {
            self.note = "Enter a name of up to 80 characters and instructions.".into();
            return;
        }
        let Some(mut items) = self.items.clone() else { return };
        if items.iter().enumerate().any(|(i,t)| Some(i) != edit.index && key(&t.name) == id) {
            self.note = "That name is taken. Choose another name or edit the existing task.".into();
            return;
        }
        let task = Task {name: name.clone(), instructions};
        if let Some(i) = edit.index { items[i] = task; } else { items.push(task); }
        if self.commit(items) { self.note = format!("Saved “{name}”. Say “Run saved task {name}”."); }
    }

    fn delete(&mut self, i: usize) {
        if self.deleting != Some(i) { self.deleting = Some(i); return; }
        let Some(mut items) = self.items.clone() else { return };
        let task = items.remove(i);
        if self.commit(items) { self.note = format!("Removed “{}”.", task.name); }
    }

    pub(super) fn sample(&mut self) {
        self.items = Some(vec![
            Task {name: "Morning review".into(), instructions: "Open my calendar and summarise today’s meetings and gaps.".into()},
            Task {name: "Editing setup".into(), instructions: "Open Premiere Pro and the Downloads folder side by side.".into()},
        ]);
    }
}

impl CompanionState {
    pub(super) fn open_tasks(&mut self) {
        self.menu_open = false;
        self.tab = ActiveTab::Tasks;
        if self.deps.is_some() && self.tasks.path.is_none() {
            self.tasks.path = Some(AppConfig::config_path().with_file_name("saved-tasks.json"));
        }
        self.tasks.load();
    }

    pub(super) fn save_from_timeline(&mut self, goal: &str) {
        self.open_tasks();
        if self.tasks.editor.is_some() {
            self.tasks.note = "Finish or cancel the current edit first.".into();
        } else if self.tasks.items.is_some() {
            self.tasks.draft(None, "", goal);
        }
    }

    pub(super) fn task_command(&mut self, command: Command) {
        self.open_tasks();
        if self.tasks.items.is_none() { return; }
        match command {
            Command::Show => {}
            Command::Run(name) => {
                let id = key(&name);
                let task = self.tasks.items.as_ref().unwrap().iter().find(|t| key(&t.name) == id);
                let Some(task) = task else {
                    self.tasks.note = "No matching task. Use the exact name shown below.".into();
                    return;
                };
                let goal = task.instructions.clone();
                if self.live_status.running || self.deps.as_ref().is_some_and(|d| d.harness.is_running())
                    || self.text_steerer.has_started() {
                    self.tasks.note = "Finish the active command before starting a saved task.".into();
                    return;
                }
                if let Some(deps) = &self.deps {
                    // Only the selected instructions enter the standard agent execution path.
                    let event = SteerEvent::text_final(&goal, goal.split_whitespace().count())
                        .in_session(buadive_voice::next_session());
                    deps.hub.send(event);
                }
                self.tasks.note.clear();
                self.tab = ActiveTab::Timeline;
                self.fresh_session = false;
            }
            Command::Remember {name, instructions} => {
                if self.tasks.editor.is_some() {
                    self.tasks.note = "Finish or cancel the current edit first.".into();
                    return;
                }
                let goal = instructions.unwrap_or_else(|| {
                    if self.fresh_session { return String::new(); }
                    self.runs.last().map(|t| t.goal.clone()).unwrap_or_default()
                });
                let name = if name.is_empty() { goal.split_whitespace().take(5).collect::<Vec<_>>().join(" ").chars().take(60).collect() } else { name };
                self.tasks.draft(None, &name, &goal);
                self.tasks.save();
            }
        }
    }
}

pub(super) fn pane(s: &CompanionState, k: &Kit, stack: bool) -> El {
    let lib = &s.tasks;
    let list = lib.items.as_deref().unwrap_or_default();
    let mut page = col().w_full().max_w(850.).gap(16.)
        .child(row().w_full().items_center().gap(8.)
            .child(text("Saved tasks").grow(1.).shrink().min_w(0.).font(inter_style(if stack {23.} else {29.}, 630.)).color(text_primary()))
            .children((lib.editor.is_none() && lib.items.is_some()).then(|| Button::new("New task")
                .icon(&ICON_NEW).variant(ButtonVariant::Contrast)
                .on_press(|s: &mut CompanionState| s.tasks.draft(None, "", "")).build(k).key("task-new"))))
        .child(field_label("Stored on this device. Only the task you run is sent to your selected model."));
    if !lib.note.is_empty() {
        page = page.child(text(lib.note.clone()).font(inter_style(14., 500.).lh(21.)).color(accent()));
    }
    if let Some(edit) = &lib.editor {
        let form = col().w_full().gap(10.)
            .child(field_label("Task name"))
            .child(TextInput::new(&edit.name).width(None).placeholder("Morning review").label("Task name")
                .on_edit(|s: &mut CompanionState| &mut s.tasks.editor.as_mut().unwrap().name)
                .build(k).key("task-name"))
            .child(field_label("Instructions"))
            .child(rune_kit::TextArea::new(&edit.instructions).width(None).auto_grow(4, 10).wrap_anywhere()
                .placeholder("Describe exactly what Deep Dive should do each time.").label("Instructions")
                .on_edit(|s: &mut CompanionState| &mut s.tasks.editor.as_mut().unwrap().instructions)
                .build(k).key("task-instructions"))
            .child(row().gap(8.).child(Button::new("Save task").variant(ButtonVariant::Contrast)
                .on_press(|s: &mut CompanionState| s.tasks.save()).build(k).key("task-save"))
                .child(Button::new("Cancel").variant(ButtonVariant::Neutral)
                .on_press(|s: &mut CompanionState| { s.tasks.editor = None; s.tasks.note.clear(); }).build(k).key("task-cancel")));
        page = page.child(section_card(if edit.index.is_some() {"Edit task"} else {"New task"}, form));
    } else if lib.items.is_some() {
        page = page.child(col().w_full().gap(7.).px(18.).py(18.).radius(7.).fill(accent().alpha(0.075))
            .child(text("Try saying").font(inter_style(13., 570.)).color(accent()))
            .child(text("“Remember this as Morning review”").font(inter_style(16., 550.)).color(text_primary()))
            .child(field_label("This saves your last request. Say “Run saved task Morning review” to repeat it.")));
        if list.is_empty() {
            page = page.child(field_label("No tasks saved yet. Create a task here or save one from the timeline."));
        }
        for (i,t) in list.iter().enumerate() {
            let name = t.name.clone();
            let deleting = lib.deleting == Some(i);
            let mut actions = row().gap(6.).items_center().flex_wrap();
            if !deleting {
                actions = actions.child(Button::new("Run").icon(&ICON_RUN).variant(ButtonVariant::Contrast)
                    .disabled(s.live_status.running)
                    .on_press(move |s: &mut CompanionState| s.task_command(Command::Run(name.clone()))).build(k).key(format!("task-run-{i}")))
                    .child(Button::new("Edit").variant(ButtonVariant::Neutral).on_press(move |s: &mut CompanionState| {
                        let task = s.tasks.items.as_ref().unwrap()[i].clone();
                        s.tasks.draft(Some(i), &task.name, &task.instructions);
                    }).build(k).key(format!("task-edit-{i}")));
            } else {
                actions = actions.child(Button::new("Cancel").variant(ButtonVariant::Neutral)
                    .on_press(|s: &mut CompanionState| s.tasks.deleting = None).build(k).key("task-keep"));
            }
            actions = actions.child(Button::new(if deleting {"Confirm delete"} else {"Delete"}).variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut CompanionState| s.tasks.delete(i)).build(k).key(format!("task-delete-{i}")));
            let copy = col().grow(1.).shrink().min_w(0.).gap(6.)
                .child(text(t.name.clone()).font(inter_style(17., 570.)).color(text_primary()))
                .child(text(t.instructions.clone()).wrap().font(inter_style(14., 430.).lh(21.)).color(text_muted()));
            let card = if stack {col().gap(14.).child(copy.w_full()).child(actions)} else {row().items_center().gap(18.).child(copy).child(actions)};
            page = page.child(card.w_full().px(18.).py(18.).radius(7.).fill(bg_surface()).border(1., border_subtle()));
        }
    }
    col().key("saved-tasks").w_full().grow(1.).shrink().min_h(0.).scroll(ScrollSpec::default())
        .clip_rounded(0.).px(if stack {16.} else {32.}).py(24.).items_center().child(page)
}

#[cfg(test)]
mod tests;

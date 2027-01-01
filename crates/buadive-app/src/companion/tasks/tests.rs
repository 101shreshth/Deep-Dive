use super::*;

#[test]
fn local_saves_are_lazy_persistent_and_preserve_duplicates() {
    let path = std::env::temp_dir().join(format!("deep-dive-{}-{}.json", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let mut s = CompanionState::preview_demo();
    s.tasks.path = Some(path.clone());
    s.live_status.running = false;
    s.goal_edit = TextEdit::new("Open calculator");
    s.submit_goal();
    assert!(s.tasks.items.is_none() && !path.exists());
    s.goal_edit = TextEdit::new("Remember this as Morning prep");
    s.submit_goal();
    assert_eq!(s.tab, ActiveTab::Tasks);
    let items = read(&path).unwrap();
    assert_eq!(items[0].instructions, s.runs.last().unwrap().goal);
    s.task_command(Command::Remember { name: "morning PREP".into(), instructions: Some("Other".into()) });
    assert!(s.tasks.note.contains("taken"));
    assert_eq!(read(&path).unwrap(), items);
    s.tasks.draft(Some(0), "Evening review", "Review notes");
    s.tasks.save();
    assert_eq!(read(&path).unwrap()[0].instructions, "Review notes");
    s.task_command(Command::Run("missing".into()));
    assert_eq!(s.tab, ActiveTab::Tasks);
    s.live_status.running = true;
    s.task_command(Command::Run("Evening review".into()));
    assert_eq!(s.tab, ActiveTab::Tasks);
    s.live_status.running = false;
    s.task_command(Command::Run("EVENING review".into()));
    assert_eq!(s.tab, ActiveTab::Timeline);
    s.tasks.delete(0);
    assert_eq!(read(&path).unwrap().len(), 1);
    s.tasks.delete(0);
    assert!(read(&path).unwrap().is_empty());
    std::fs::write(&path, "not JSON").unwrap();
    s.tasks.items = None;
    s.task_command(Command::Remember {name:"test".into(), instructions: Some("other".into())});
    assert!(s.tasks.items.is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not JSON");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn saved_task_navigation_editor_and_actions() {
    for (size, nav) in [((390.,700.), "mobile-tasks"), ((1140.,720.), "nav-tasks")] {
        let mut state = CompanionState::preview_demo();
        state.live_status.running = false;
        let mut rt = preview_runtime(state, size, 1.);
        rt.frame(0.);
        rt.click(nav);
        rt.click("task-new");
        assert!(rt.find("task-instructions").is_some());
        rt.state.tasks.draft(None, "Morning review", "Review notes");
        rt.frame(0.1);
        rt.click("task-save");
        rt.click("task-edit-0");
        rt.click("task-cancel");
        rt.click("task-delete-0");
        rt.click("task-keep");
        rt.click("task-run-0");
        assert_eq!(rt.state.tab, ActiveTab::Timeline);
    }
}

#[test]
fn voice_routes_locally_without_agent_or_history() {
    let hub = SteeringHub::new();
    let mut commands = hub.saved_commands();
    let mut agent = hub.subscribe();
    assert!(!hub.route_saved_command("Open Claude"));
    assert!(hub.route_saved_command("Deep Dive, show my saved tasks"));
    assert_eq!(commands.try_recv().unwrap(), Command::Show);
    assert!(hub.route_saved_command("Run saved task Morning review"));
    assert_eq!(commands.try_recv().unwrap(), Command::Run("Morning review".into()));
    assert!(agent.try_recv().is_err());
}

#[test]
fn saved_task_requests_do_not_emit_partial_goals() {
    for command in ["Remember task Morning prep to open the calendar", "Run task Morning prep",
        "Deep Dive, I want you to remember this as Editing setup", "Show my saved tasks"] {
        let mut voice = IncrementalWordSteerer::new(3);
        let mut typed = IncrementalWordSteerer::new(3);
        let mut prefix = String::new();
        for word in command.split_whitespace() {
            prefix.push_str(word);
            prefix.push(' ');
            assert_eq!(voice.on_partial_adaptive(&prefix, false).0, SteerDecision::None, "{prefix}");
            assert_eq!(typed.on_partial(&prefix, true), SteerDecision::None, "{prefix}");
        }
        assert!(!voice.has_started() && !typed.has_started());
    }
}

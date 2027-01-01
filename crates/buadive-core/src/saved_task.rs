//! Explicit local commands. This recogniser never reads the user's task library.
use parking_lot::RwLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Show,
    Remember { name: String, instructions: Option<String> },
    Run(String),
}

const INTRO: &[&str] = &["hey", "please", "can you", "could you", "i want you to", "deep dive",
    "deepdive", "hell dive", "helldive"];
/// The user's own names for the assistant, from their private settings. Never store personal names in source.
static NAMES: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Names are separated by commas.
pub fn set_names(names: &str) {
    *NAMES.write() = names.split(',').map(str::trim).filter(|s| !s.is_empty()).map(Into::into).collect();
}

fn introductions(names: &[String]) -> impl Iterator<Item = &str> {
    INTRO.iter().copied().chain(names.iter().map(String::as_str))
}
const SHOW: &[&str] = &["show my tasks", "show my saved tasks", "show saved tasks", "list my saved tasks",
    "list saved tasks", "open saved tasks", "show me my saved tasks", "what are my saved tasks"];
const LAST: &[&str] = &["remember this", "remember this task", "save this task", "remember that task"];
const SAVE: &[&str] = &["remember task", "remember a task called", "save task", "save a task called"];
// Cohere sometimes hears "saved" as "save" before "task".
const RUN: &[&str] = &["run saved task", "run save task", "run my saved task", "run task", "repeat saved task"];

fn after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    if !s.get(..key.len())?.eq_ignore_ascii_case(key) { return None; }
    let rest = &s[key.len()..];
    let sep = [' ', ':', ',', '\n', '\t', '.', '\u{2014}'];
    (rest.is_empty() || rest.starts_with(sep)).then(|| rest.trim_start_matches(sep))
}

fn body(mut s: &str) -> &str {
    s = s.trim().trim_end_matches(['?', '!', '.']).trim_end();
    let names = NAMES.read();
    while let Some(rest) = introductions(&names).find_map(|p| after(s, p)) { s = rest; }
    s
}

pub fn pending(raw: &str) -> bool {
    let s = body(raw);
    if s.is_empty() { return !raw.trim().is_empty(); }
    let prefix = |p: &&str| p.get(..s.len()).is_some_and(|head| head.eq_ignore_ascii_case(s));
    introductions(&NAMES.read()).any(|p| prefix(&p)) || SHOW.iter().chain(LAST).chain(SAVE).chain(RUN)
        .any(|p| prefix(p) || after(s, p).is_some())
}

pub fn parse(raw: &str) -> Option<Command> {
    let s = body(raw);
    if SHOW.iter().any(|p| s.eq_ignore_ascii_case(p)) { return Some(Command::Show); }
    if after(s, "run task manager").is_some() { return None; }
    if let Some(name) = RUN.iter().find_map(|p| after(s, p)) {
        return Some(Command::Run(name.to_owned()));
    }
    if let Some(rest) = LAST.iter().rev().find_map(|p| after(s, p)) {
        if rest.is_empty() || after(rest, "as").is_some() {
            return Some(Command::Remember { name: after(rest,"as").unwrap_or("").to_owned(), instructions: None });
        }
        // An instruction after "remember this" is saved in its own right.
        return Some(Command::Remember { name: String::new(), instructions: Some(rest.to_owned()) });
    }
    let rest = SAVE.iter().find_map(|p| after(s, p))?;
    let lower = rest.to_ascii_lowercase();
    let (name, goal) = [":", " to ", ", ", " — "].iter()
        .filter_map(|sep| lower.find(sep).map(|i| (i, sep.len()))).min()
        .map(|(i, n)| (&rest[..i], rest[i+n..].trim()))
        .unwrap_or((rest, ""));
    Some(Command::Remember { name: name.trim().into(), instructions: Some(goal.to_owned()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_commands_preserve_case_and_accept_voice_punctuation() {
        assert_eq!(parse("Deep Dive, I want you to remember this as Morning prep."),
            Some(Command::Remember { name: "Morning prep".into(), instructions: None }));
        assert_eq!(parse("Remember task Morning prep to Open Claude and review notes."),
            Some(Command::Remember { name: "Morning prep".into(), instructions: Some("Open Claude and review notes".into()) }));
        assert_eq!(parse("Save task Inbox: Read the list."), Some(Command::Remember {
            name: "Inbox".into(), instructions: Some("Read the list".into()) }));
        assert_eq!(parse("Deep Dive, run task Morning prep."), Some(Command::Run("Morning prep".into())));
        assert_eq!(parse("Run Save Task Morning Review."), Some(Command::Run("Morning Review".into())));
        assert_eq!(parse("Show my saved tasks!"), Some(Command::Show));
        for text in ["Open Claude", "Run Task Manager", "Don't run task inbox", "Show my tasks in Outlook",
                     "Remember to send this tomorrow", "Remember thisword"] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
    #[test]
    fn private_names_introduce_commands() {
        let named = "Captain Nemo, I want you to remember this as morning review.";
        assert_eq!(parse(named), None);
        set_names(" Nautilus, captain nemo ,,");
        let remembered = Some(Command::Remember { name: "morning review".into(), instructions: None });
        assert_eq!(parse(named), remembered);
        assert_eq!(parse(&named.replace("Captain Nemo", "Nautilus")), remembered);
        assert!(pending("Captain Ne"));
        set_names("");
        assert_eq!(parse(named), None);
    }
    #[test]
    #[ignore = "local latency measurement"]
    fn measure_ordinary_command() {
        let now = std::time::Instant::now();
        for _ in 0..100_000 {
            let input = std::hint::black_box("Open my Downloads folder and sort the files by name");
            assert!(!pending(input));
            assert!(parse(input).is_none());
        }
        println!("ordinary prefix plus final check {:?} per request", now.elapsed() / 100_000);
    }
    #[test]
    fn ordinary_prefix_check() {
        assert!(!pending("Open the Downloads folder"));
        for s in ["remember th", "Run task", "Show my saved", "Deep Dive, remember this as desk"] {
            assert!(pending(s), "{s}");
        }
    }
}

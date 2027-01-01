//! The version in use and its patch notes. The notes are CHANGELOG.md at the time of the build.
use super::super::*;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const CHANGELOG: &str = include_str!("../../../../../CHANGELOG.md");

struct Release {
    name: String,
    date: String,
    notes: Vec<String>,
}

/// Markdown links become their text. Code and bold marks are dropped.
fn plain(markdown: &str) -> String {
    let (mut out, mut rest) = (String::new(), markdown);
    while let Some((before, after)) = rest.split_once('[') {
        out += before;
        match after.split_once("](").and_then(|(label, url)| Some((label, url.split_once(')')?.1))) {
            Some((label, tail)) => {
                out += label;
                rest = tail;
            }
            None => {
                out.push('[');
                rest = after;
            }
        }
    }
    (out + rest).replace("**", "").replace('`', "")
}

/// Every version in the changelog, newest first.
fn releases(changelog: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    for line in changelog.lines().map(str::trim) {
        if let Some(title) = line.strip_prefix("## ") {
            let title = plain(title);
            let (name, date) = title.split_once(" · ").unwrap_or((&title, ""));
            releases.push(Release { name: name.into(), date: date.into(), notes: Vec::new() });
        } else if let Some(release) = releases.last_mut().filter(|_| !line.is_empty()) {
            release.notes.push(plain(line.strip_prefix("- ").unwrap_or(line)));
        }
    }
    releases
}

fn notes(release: &Release) -> El {
    col().w_full().gap(9.).children(release.notes.iter().map(|note| {
        row().w_full().gap(10.)
            .child(el().size(5., 5.).mt(7.).fill(accent()))
            .child(col().grow(1.).shrink().min_w(0.)
                .child(text(note.clone()).font(style_for_text(note, 13.5, 430.).lh(20.)).color(text_primary()).wrap()))
    }))
}

pub(super) fn update_settings(s: &CompanionState, k: &Kit) -> El {
    let lang = s.lang();
    let releases = releases(CHANGELOG);
    let current = releases.iter().position(|r| r.name == format!("v{VERSION}"));
    let mut about = col().w_full().gap(14.)
        .child(row().w_full().items_center().flex_wrap().gap(12.)
            .child(logo(34.))
            .child(text(format!("Deep Dive {VERSION}")).font(inter_style(20., 600.).lh(26.)).color(text_primary()))
            .child(pill_badge(tr(lang, "You're using this version"), success_color())));
    if let Some(release) = current.map(|i| &releases[i]).filter(|r| !r.date.is_empty()) {
        about = about.child(field_label(&i18n::released_on(lang, &release.date)));
    }
    let (ready, available) = (crate::updates::ready(), crate::updates::available());
    let blocked = ready && s.busy_for_update();
    about = about.child(field_label(tr(lang, if blocked { "Finish your task, then install and restart." }
        else { "One click downloads the new version, checks it and restarts Deep Dive. Your settings, tasks and voice models stay." })));
    let mut actions = row().w_full().items_center().flex_wrap().gap(12.);
    if ready || available.is_some() {
        let label = match &available {
            Some(version) if !ready => i18n::update_to(lang, version),
            _ => tr(lang, "Install and restart").into(),
        };
        actions = actions.child(Button::new(&label).variant(ButtonVariant::Contrast)
            .disabled(blocked || s.checking || s.updating.is_some())
            .on_press(|s: &mut CompanionState| s.start_update()).build(k).key("get-update"));
    }
    if let Some(version) = available {
        actions = actions.child(Button::new(tr(lang, "See what's new")).variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut CompanionState| {
                if let Err(e) = buadive_cursor::AppCatalog::open_url(&crate::updates::release_page(&version)) {
                    s.toast = Some(e.to_string());
                }
            })
            .build(k).key("update-notes"));
    } else if !ready {
        actions = actions.child(Button::new(tr(lang, "Check now")).disabled(s.checking).variant(ButtonVariant::Neutral)
            .on_press(|s: &mut CompanionState| s.check_updates()).build(k).key("check-updates"));
    }
    if let Some(percent) = s.updating {
        actions = actions.child(field_label(&i18n::downloading_update(lang, percent)));
    } else if s.checking {
        actions = actions.child(field_label(tr(lang, "Checking GitHub…")));
    } else if !s.update_status.is_empty() {
        actions = actions.child(field_label(&i18n::localize_update_status(lang, &s.update_status)));
    }
    let mut page = col().w_full().gap(16.).child(section_card(tr(lang, "App updates"), about.child(actions)));
    if let Some(i) = current {
        page = page.child(section_card(&i18n::whats_new_in(lang, VERSION), notes(&releases[i])));
    }
    let earlier = &releases[current.map_or(0, |i| i + 1)..];
    if earlier.is_empty() {
        return page;
    }
    page = page.child(row().child(Button::new(tr(lang, if s.show_earlier_notes { "Hide earlier versions" } else { "Show earlier versions" }))
        .variant(ButtonVariant::GhostMuted)
        .on_press(|s: &mut CompanionState| s.show_earlier_notes = !s.show_earlier_notes)
        .build(k).key("earlier-notes")));
    if s.show_earlier_notes {
        page = page.children(earlier.iter().map(|r| {
            let title = if r.date.is_empty() { r.name.clone() } else { format!("{} · {}", r.name, r.date) };
            section_card(&title, notes(r))
        }));
    }
    page
}

#[test]
fn the_running_version_has_patch_notes() {
    let releases = releases(CHANGELOG);
    let current = releases.iter().find(|r| r.name == format!("v{VERSION}")).expect("Add this version to CHANGELOG.md");
    assert!(!current.notes.is_empty() && !current.date.is_empty());
    for note in releases.iter().flat_map(|r| &r.notes) {
        assert!(!note.contains("](") && !note.contains("**") && !note.starts_with("- "), "{note}");
    }
}

#[test]
fn patch_notes_are_plain_text() {
    let parsed = releases("# History\r\n\r\n## [v2.0.0](https://a.b/c) · 3 May\r\n\r\n- Added [a **bold** link](https://a.b) and `code` [draft].\r\n\r\n## Old\nFirst release.\n");
    assert_eq!((parsed[0].name.as_str(), parsed[0].date.as_str()), ("v2.0.0", "3 May"));
    assert_eq!(parsed[0].notes, ["Added a bold link and code [draft]."]);
    assert_eq!((parsed[1].name.as_str(), parsed[1].date.as_str()), ("Old", ""));
    assert_eq!(parsed[1].notes, ["First release."]);
}

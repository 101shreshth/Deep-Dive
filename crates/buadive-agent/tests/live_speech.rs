//! What is said, or muted in the middle of a sentence, while a task is running.
//! A scripted model runs on loopback. Nothing is clicked, typed, opened or heard.
#![cfg(any(windows, target_os = "linux"))]

use buadive_agent::{AgentHarness, AgentRunOutcome, ToolExecutor};
use buadive_core::{AppConfig, ProviderKind, RunTrace, SteerEvent, SteerSignal, SteeringHub, TraceStore};
use buadive_cursor::AppCatalog;
use buadive_providers::ProviderEngine;
use buadive_uia::UiaEngine;
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

const GOAL: &str = "Explain what a keyboard is";

fn said(utterance: u64, words: &str) -> SteerEvent {
    SteerEvent::voice_final(words, words.split_whitespace().count()).in_session(77).in_utterance(utterance)
}

fn saying(utterance: u64, words: &str) -> SteerEvent {
    SteerEvent::voice_partial(words, words, words.split_whitespace().count())
        .in_session(77).in_utterance(utterance)
}

/// What the microphone button does to the sentence being spoken.
fn mute(hub: &SteeringHub, utterance: u64) {
    hub.withdraw_speech(utterance);
}

async fn pause(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

struct Ran {
    out: AgentRunOutcome,
    trace: RunTrace,
    requests: Vec<String>,
    /// From the first request to the model. Reading the real screen before it takes as long as it takes.
    took: Duration,
}

impl Ran {
    fn saw(&self, title: &str) -> bool {
        self.trace.events.iter().any(|e| e.title == title)
    }

    /// The task ended as if nothing had been said.
    fn finished_undisturbed(&self, summary: &str) {
        assert!(self.out.success, "{}", self.out.summary);
        assert_eq!(self.out.summary, summary);
        assert_eq!(self.trace.goal, GOAL);
        assert_eq!(self.out.task_record.as_ref().unwrap().goal, GOAL);
    }
}

/// Runs `first` while `script` speaks. `answer` maps a request and its number to a delay and a reply.
async fn run<F, S>(first: SteerEvent, answer: fn(usize, &str) -> (u64, Value), script: S) -> Ran
where
    S: FnOnce(SteeringHub, mpsc::UnboundedReceiver<usize>) -> F,
    F: Future<Output = ()> + Send + 'static,
{
    static UIA: OnceLock<UiaEngine> = OnceLock::new();
    let uia = UIA.get_or_init(|| UiaEngine::start().unwrap()).clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&requests);
    let first_asked = Arc::new(OnceLock::<Instant>::new());
    let on_ask = Arc::clone(&first_asked);
    let (asked, asks) = mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let (seen, asked, on_ask) = (Arc::clone(&seen), asked.clone(), Arc::clone(&on_ask));
            tokio::spawn(async move {
                let mut sock = BufReader::new(sock);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if sock.read_line(&mut line).await.unwrap_or(0) == 0 || line.trim().is_empty() { break; }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                if sock.read_exact(&mut body).await.is_err() { return; }
                let body = String::from_utf8_lossy(&body).into_owned();
                on_ask.get_or_init(Instant::now);
                let n = {
                    let mut seen = seen.lock();
                    seen.push(body.clone());
                    seen.len() - 1
                };
                let _ = asked.send(n);
                let (delay, reply) = answer(n, &body);
                pause(delay).await;
                let json = json!({"choices": [{"message": {"content": reply.to_string()}}]}).to_string();
                // A cancelled request has gone by now.
                let _ = sock.get_mut().write_all(format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{json}",
                    json.len()
                ).as_bytes()).await;
            });
        }
    });

    let hub = SteeringHub::new();
    let traces = TraceStore::new();
    let providers = ProviderEngine::new();
    let harness = AgentHarness::new(
        providers.clone(), ToolExecutor::new(uia, None, AppCatalog::new_indexed()), traces.clone(), hub.clone(),
    );
    let mut cfg = AppConfig::default();
    cfg.provider = ProviderKind::OpenAiByok;
    cfg.model = "mute-loopback".into();
    cfg.byok.openai_base_url = format!("http://{addr}");
    cfg.byok.openai_api_key = "test-key".into();
    cfg.animate_cursor = false;
    cfg.network_health_monitoring = false;
    providers.for_account(cfg.account_id(&cfg.provider)).mark_ready(
        &cfg.provider, cfg.api(), &cfg.model, cfg.reasoning_effort, cfg.codex_fast_enabled(), 15,
    );
    let mut rx = hub.subscribe();
    let speaker = tokio::spawn(script(hub.clone(), asks));
    let out = tokio::time::timeout(Duration::from_secs(20), harness.run_with_events(first, cfg, None, None, &mut rx))
        .await.expect("the task never finished").unwrap();
    let took = first_asked.get().expect("the model was never asked").elapsed();
    speaker.abort();
    server.abort();
    // A remark for someone else leaves no record.
    let trace = traces.get_run(&out.run_id).unwrap_or_else(|| RunTrace::new("", "", "", ""));
    let requests = requests.lock().clone();
    eprintln!("[MUTE] {} request(s), {took:?}, goal {:?}, summary {:?}", requests.len(), trace.goal, out.summary);
    Ran { out, trace, requests, took }
}

#[tokio::test(flavor = "multi_thread")]
async fn muting_an_added_clause_keeps_the_answer_already_on_its_way() {
    let ran = run(said(1, GOAL), |_, _| (700, json!({"done": "It has keys"})), async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        hub.send(saying(2, "and also mention the"));
        pause(200).await;
        mute(&hub, 2);
        // The capture thread can still be sending what it heard before the click.
        hub.send(saying(2, "and also mention the price of"));
    }).await;
    ran.finished_undisturbed("It has keys");
    assert_eq!(ran.requests.len(), 1, "the running request must not be repeated");
    assert!(ran.took < Duration::from_millis(2000), "waited for speech that will never come: {:?}", ran.took);
}

#[tokio::test(flavor = "multi_thread")]
async fn muting_a_change_of_subject_brings_the_task_back() {
    for words in ["summarise my unread emails from", "okay now summarise my unread emails"] {
        let ran = run(said(1, GOAL), |n, body| match n {
            0 => (3000, json!({"done": "Too late"})),
            _ if body.contains("unread emails") && !body.contains("[RESUMED TASK]") => (3000, json!({"done": "Read emails"})),
            _ => (50, json!({"done": "It has keys"})),
        }, async move |hub: SteeringHub, mut asks| {
            asks.recv().await;
            hub.send(saying(2, words));
            asks.recv().await;
            pause(100).await;
            mute(&hub, 2);
        }).await;
        ran.finished_undisturbed("It has keys");
        assert!(ran.saw("Resuming task"), "{words}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn muting_keeps_the_queue() {
    let ran = run(said(1, GOAL), |n, body| match n {
        0 => (3000, json!({"done": "Too late"})),
        _ if body.contains("unread emails") && !body.contains("[RESUMED TASK]") => (3000, json!({"done": "Read emails"})),
        _ if body.contains("GOAL: explain what a mouse is") || n > 2 => (50, json!({"done": "It has buttons"})),
        _ => (50, json!({"done": "It has keys"})),
    }, async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        hub.send(said(2, "after that, explain what a mouse is"));
        pause(50).await;
        hub.send(saying(3, "summarise my unread emails from"));
        asks.recv().await;
        pause(100).await;
        mute(&hub, 3);
    }).await;
    assert!(ran.out.success);
    assert_eq!(ran.out.summary, "It has buttons");
    assert!(ran.saw("Starting queued task"));
    assert!(ran.out.history.iter().any(|t| t.goal == GOAL && t.summary == "It has keys"), "{:?}", ran.out.history);
}

#[tokio::test(flavor = "multi_thread")]
async fn muting_a_half_spoken_wait_does_not_hold_the_task() {
    let ran = run(said(1, GOAL), |_, _| (300, json!({"done": "It has keys"})), async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        hub.hold_for_speech(2);
        hub.send(saying(2, "wait").with_signal(SteerSignal::Hold));
        pause(900).await;
        assert!(hub.is_paused(), "nothing may act while the user is saying wait");
        mute(&hub, 2);
    }).await;
    ran.finished_undisturbed("It has keys");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_wait_still_holds_the_task() {
    let ran = run(said(1, GOAL), |_, _| (3000, json!({"done": "It has keys"})), async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        hub.hold_for_speech(2);
        hub.send(saying(2, "wait").with_signal(SteerSignal::Hold));
        pause(100).await;
        hub.send(said(2, "wait, hold on").with_signal(SteerSignal::Hold));
    }).await;
    assert!(ran.out.summary.starts_with("Paused and held"), "{}", ran.out.summary);
}

#[tokio::test(flavor = "multi_thread")]
async fn muting_while_a_tool_runs_lets_it_finish() {
    let ran = run(said(1, GOAL), |n, _| if n == 0 {
        (20, json!({"steps": [{"tool": "list_apps", "args": {"query": "calc"}}, {"tool": "wait", "args": {"ms": 900}}]}))
    } else {
        (20, json!({"done": "It has keys"}))
    }, async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        pause(400).await;
        hub.send(saying(2, "and also mention the"));
        pause(50).await;
        mute(&hub, 2);
    }).await;
    ran.finished_undisturbed("It has keys");
    // The cancelled turn stays in the provider's history. The new one must not repeat it.
    let last: Value = serde_json::from_str(ran.requests.last().unwrap()).unwrap();
    let asked = last["messages"].as_array().unwrap().last().unwrap().to_string();
    assert!(asked.contains(&format!("GOAL: {GOAL}\\n")) && !asked.contains("and also mention"), "{asked}");
}

#[tokio::test(flavor = "multi_thread")]
async fn muting_the_sentence_that_started_a_task_keeps_the_task() {
    let ran = run(saying(1, GOAL), |_, _| (500, json!({"done": "It has keys"})), async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        mute(&hub, 1);
    }).await;
    ran.finished_undisturbed("It has keys");
    assert_eq!(ran.requests.len(), 1);
    assert!(ran.took < Duration::from_millis(1800), "{:?}", ran.took);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_and_stop_still_work_after_muting() {
    let ran = run(said(1, GOAL), |_, body| if body.contains("mention laptops") {
        (20, json!({"done": "Laptops have one"}))
    } else {
        (900, json!({"done": "It has keys"}))
    }, async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        hub.send(saying(2, "and also say the"));
        pause(50).await;
        mute(&hub, 2);
        pause(50).await;
        hub.send(SteerEvent::text_final("but mention laptops", 3));
    }).await;
    assert!(ran.out.success);
    assert_eq!(ran.out.summary, "Laptops have one");
    assert!(ran.trace.goal.contains("mention laptops") && !ran.trace.goal.contains("also say"), "{}", ran.trace.goal);

    let ran = run(said(1, GOAL), |_, _| (5000, json!({"done": "It has keys"})), async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        hub.send(saying(2, "and also say the"));
        mute(&hub, 2);
        pause(50).await;
        hub.request_cancel();
    }).await;
    assert!(!ran.out.success);
    assert!(ran.out.summary.contains("Cancelled"), "{}", ran.out.summary);
    assert!(ran.took < Duration::from_secs(3), "{:?}", ran.took);
}

/// A finished sentence as the microphone sends it, with the signal it was given.
fn heard(utterance: u64, words: &str) -> SteerEvent {
    said(utterance, words).with_signal(buadive_voice::steerer::classify_speech_signal(words))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spoken_correction_changes_the_task_instead_of_holding_it() {
    for words in ["Actually, use bullet points", "Wait, make it shorter", "No, wait, use bullet points"] {
        let ran = run(said(1, GOAL), |n, _| if n == 0 {
            (3000, json!({"done": "Too late"}))
        } else {
            (50, json!({"done": "It has keys"}))
        }, async move |hub: SteeringHub, mut asks| {
            asks.recv().await;
            hub.send(heard(2, words));
        }).await;
        assert!(ran.out.success && ran.out.summary == "It has keys", "{words}: {}", ran.out.summary);
        assert!(ran.trace.goal.contains(GOAL) && ran.trace.goal.contains(words), "{words}: {}", ran.trace.goal);
        assert!(ran.took < Duration::from_millis(2500), "{words}: {:?}", ran.took);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spoken_replacement_drops_the_old_task() {
    let ran = run(said(1, GOAL), |n, _| if n == 0 {
        (3000, json!({"done": "Too late"}))
    } else {
        (50, json!({"done": "Found one"}))
    }, async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        hub.send(heard(2, "Actually, find a recipe for dal"));
    }).await;
    assert!(ran.out.success && ran.out.summary == "Found one", "{}", ran.out.summary);
    assert!(!ran.requests.last().unwrap().contains(&format!("GOAL: {GOAL}\\n")));
}

/// A finished sentence from a microphone that was left open.
#[cfg(windows)]
fn overheard(utterance: u64, words: &str) -> SteerEvent {
    let mut event = heard(utterance, words);
    event.overheard = true;
    event
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_remark_for_someone_else_gets_no_reply() {
    let ran = run(overheard(1, "Are we still on for dinner?"), |_, body| {
        (50, if body.contains("return exactly") { json!({"ignore": true}) } else { json!({"done": "I don't know"}) })
    }, async |_hub: SteeringHub, _asks| {}).await;
    assert!(ran.out.success && ran.out.summary.is_empty(), "{:?}", ran.out.summary);
    assert_eq!(ran.requests.len(), 1);
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn only_overheard_words_are_questioned() {
    // Held shortcut, "Hey Dive" and typed text. The model must not wonder whether they are meant for it.
    let ran = run(heard(1, GOAL), |_, _| (50, json!({"done": "It has keys"})), async |_hub: SteeringHub, _asks| {}).await;
    ran.finished_undisturbed("It has keys");
    assert!(!ran.requests[0].contains("The microphone was left open"));
    let ran = run(overheard(1, GOAL), |_, _| (50, json!({"done": "It has keys"})), async |_hub: SteeringHub, _asks| {}).await;
    ran.finished_undisturbed("It has keys");
    assert!(ran.requests[0].contains("The microphone was left open"));
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_request_right_after_a_remark_keeps_its_reply_and_record() {
    let ran = run(overheard(1, "Are we still on for dinner?"), |_, body| {
        if body.contains("return exactly") { (1500, json!({"ignore": true})) } else { (50, json!({"done": "It has keys"})) }
    }, async |hub: SteeringHub, mut asks| {
        asks.recv().await;
        hub.send(heard(2, GOAL));
    }).await;
    assert!(ran.out.success && ran.out.summary == "It has keys", "{}", ran.out.summary);
    assert!(ran.trace.goal.contains(GOAL), "{:?}", ran.trace.goal);
    assert_eq!(ran.trace.summary.as_deref(), Some("It has keys"));
    assert!(!ran.saw("Resuming task"), "a remark is no task to come back to");
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn nothing_overheard_can_silence_a_running_task() {
    for words in ["The second one", "Actually, use bullet points", "Actually, find a recipe for dal"] {
        let ran = run(heard(1, GOAL), |n, body| match n {
            0 => (1500, json!({"done": "Too late"})),
            _ if body.contains("return exactly") => (50, json!({"ignore": true})),
            _ => (50, json!({"done": "It has keys"})),
        }, async move |hub: SteeringHub, mut asks| {
            asks.recv().await;
            hub.send(overheard(2, words));
        }).await;
        assert!(ran.out.success && ran.out.summary == "It has keys", "{words}: {}", ran.out.summary);
        assert_eq!(ran.trace.summary.as_deref(), Some("It has keys"), "{words}");
    }
}

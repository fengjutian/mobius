//! The session, end to end: a real host process, a real conversation.
//!
//! The host is the fake one that is built next to this crate: it is a program
//! of the repository, so the checks do not need Node or a real extension.
//! What is checked here is the editor's side of the conversation: the
//! handshake, the loading of an extension, the running of a command, and what
//! the host says when it misbehaves.

use std::time::{Duration, Instant};

use mobius_extension_host::protocol::ExtensionSpec;
use mobius_extension_host::{HostEvent, HostSession, LoadedExtension, Subject};

const HOST: &str = env!("CARGO_BIN_EXE_fake-extension-host");

/// Collects the events of the host until the wanted one is there.
fn wait_for<F>(session: &mut HostSession, wanted: F) -> Vec<HostEvent>
where
    F: Fn(&[HostEvent]) -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen: Vec<HostEvent> = Vec::new();
    while Instant::now() < deadline {
        seen.extend(session.pump());
        if wanted(&seen) {
            return seen;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing the host said was wanted; it said {seen:?}");
}

/// Whether one of the events is an answer about that subject.
fn answered(events: &[HostEvent], subject: &Subject) -> Option<HostEvent> {
    events
        .iter()
        .find(|event| {
            matches!(
                event,
                HostEvent::Answer { subject: one, .. } if one == subject
            )
        })
        .cloned()
}

/// The extension the host is told about.
///
/// **One host serves one extension**: that is what the isolation is for, and
/// it is what makes the permission of the extension mean something.
fn one() -> ExtensionSpec {
    ExtensionSpec {
        id: "one".to_owned(),
        folder: "C:/ext/one".to_owned(),
        main: "./main.js".to_owned(),
        activation: Vec::new(),
        permissions: Vec::new(),
    }
}

/// The host that is started, with the extension it serves.
fn a_session(args: &[String]) -> HostSession {
    HostSession::start(HOST, args, &one(), "0.10.0").expect("the fake host starts")
}

/// The host that is started, with the extension it serves.
fn a_session_of(args: &[String], extension: &ExtensionSpec) -> HostSession {
    HostSession::start(HOST, args, extension, "0.10.0").expect("the fake host starts")
}

#[test]
fn the_host_says_hello_and_the_session_is_ready() {
    let mut session = a_session(&[]);
    let events = wait_for(&mut session, |events| {
        answered(events, &Subject::Handshake).is_some()
    });
    let answer = answered(&events, &Subject::Handshake).expect("the host said hello");
    match answer {
        HostEvent::Answer { error, result, .. } => {
            assert!(error.is_none(), "got {error:?}");
            assert_eq!(
                result,
                Some(serde_json::json!({ "ok": true, "name": "fake", "extensions": ["one"] })),
                "the host said what it is"
            );
        }
        other => panic!("expected an answer, got {other:?}"),
    }
    session.shutdown();
}

#[test]
fn the_host_says_which_extensions_it_was_told_about() {
    // The host is told which extensions there are when it is started: a host
    // that was not started again does not know about the extension that was
    // just installed, and the editor has to be able to see the difference.
    let mut session = a_session_of(
        &[],
        &ExtensionSpec {
            id: "codeweaver.one".to_owned(),
            folder: "C:/ext/one".to_owned(),
            main: "./main.js".to_owned(),
            activation: Vec::new(),
            permissions: Vec::new(),
        },
    );
    let events = wait_for(&mut session, |events| {
        answered(events, &Subject::Handshake).is_some()
    });
    let answer = answered(&events, &Subject::Handshake).expect("the host said hello");
    match answer {
        HostEvent::Answer { result, .. } => {
            let result = result.expect("the host answered");
            assert_eq!(
                result["extensions"],
                serde_json::json!(["codeweaver.one"]),
                "the host was told about the extension"
            );
        }
        other => panic!("expected an answer, got {other:?}"),
    }
    session.shutdown();
}

#[test]
fn a_command_loads_its_extension_first_and_is_run_afterwards() {
    let mut session = a_session(&[]);
    let extension = LoadedExtension::new("one", "C:/ext/one", "./main.js");
    session
        .run_command("one.go", &extension, serde_json::Value::Null)
        .expect("the command is asked for");

    let events = wait_for(&mut session, |events| {
        answered(events, &Subject::Command("one.go".to_owned())).is_some()
    });
    let loading =
        answered(&events, &Subject::Activate("one".to_owned())).expect("the extension was loaded");
    match loading {
        HostEvent::Answer { error, .. } => assert!(error.is_none(), "got {error:?}"),
        other => panic!("expected an answer, got {other:?}"),
    }
    let run = answered(&events, &Subject::Command("one.go".to_owned())).expect("it ran");
    match run {
        HostEvent::Answer { error, result, .. } => {
            assert!(error.is_none(), "got {error:?}");
            assert_eq!(result, Some(serde_json::json!({ "ran": "one.go" })));
        }
        other => panic!("expected an answer, got {other:?}"),
    }
    session.shutdown();
}

#[test]
fn a_command_of_an_extension_that_is_already_loaded_is_run_right_away() {
    let mut session = a_session(&[]);
    let extension = LoadedExtension::new("one", "C:/ext/one", "./main.js");
    session
        .run_command("one.go", &extension, serde_json::Value::Null)
        .expect("the command is asked for");
    wait_for(&mut session, |events| {
        answered(events, &Subject::Activate("one".to_owned())).is_some()
    });

    // The second command does not load the extension again.
    session
        .run_command("one.twice", &extension, serde_json::Value::Null)
        .expect("the command is asked for");
    let events = wait_for(&mut session, |events| {
        answered(events, &Subject::Command("one.twice".to_owned())).is_some()
    });
    assert!(
        answered(&events, &Subject::Activate("one".to_owned())).is_none(),
        "the extension was not loaded a second time"
    );
    session.shutdown();
}

#[test]
fn the_message_of_the_host_is_a_message_for_the_person() {
    let mut session = a_session(&[]);
    let events = wait_for(&mut session, |events| {
        events
            .iter()
            .any(|event| matches!(event, HostEvent::Message(_)))
    });
    let said = events
        .iter()
        .find_map(|event| match event {
            HostEvent::Message(text) => Some(text.clone()),
            _ => None,
        })
        .expect("the host said something");
    assert_eq!(said, "fake host says hello");
    session.shutdown();
}

#[test]
fn the_log_of_the_host_is_a_line_of_log() {
    let mut session = a_session(&[]);
    let events = wait_for(&mut session, |events| {
        events
            .iter()
            .any(|event| matches!(event, HostEvent::Log(_)))
    });
    let said = events
        .iter()
        .find_map(|event| match event {
            HostEvent::Log(text) => Some(text.clone()),
            _ => None,
        })
        .expect("the host wrote a line");
    assert_eq!(said, "fake host ready");
    session.shutdown();
}

#[test]
fn a_host_that_says_something_that_is_not_a_message_is_reported() {
    let mut session = a_session(&["--bad-line".to_owned()]);
    let events = wait_for(&mut session, |events| {
        events
            .iter()
            .any(|event| matches!(event, HostEvent::Broken(_)))
    });
    let said = events
        .iter()
        .find_map(|event| match event {
            HostEvent::Broken(text) => Some(text.clone()),
            _ => None,
        })
        .expect("the host said nonsense");
    assert!(said.contains("JSON"), "got {said}");
    session.shutdown();
}

#[test]
fn an_extension_that_cannot_be_loaded_says_why_the_command_did_not_run() {
    let mut session = a_session(&["--fail-activate".to_owned()]);
    let extension = LoadedExtension::new("one", "C:/ext/one", "./main.js");
    session
        .run_command("one.go", &extension, serde_json::Value::Null)
        .expect("the command is asked for");

    let events = wait_for(&mut session, |events| {
        answered(events, &Subject::Command("one.go".to_owned())).is_some()
    });
    let run = answered(&events, &Subject::Command("one.go".to_owned())).expect("it was answered");
    match run {
        HostEvent::Answer { error, .. } => {
            let error = error.expect("the command did not run");
            assert!(error.contains("没有加载起来"), "got {error}");
        }
        other => panic!("expected an answer, got {other:?}"),
    }
    session.shutdown();
}

#[test]
fn a_question_of_the_host_is_handed_over_and_answered() {
    let mut session = a_session(&["--ask-editor".to_owned()]);
    let extension = LoadedExtension::new("one", "C:/ext/one", "./main.js");
    session
        .run_command("one.go", &extension, serde_json::Value::Null)
        .expect("the command is asked for");

    // The host asks the editor something: the question comes with the
    // number it will be answered with.
    let events = wait_for(&mut session, |events| {
        events
            .iter()
            .any(|event| matches!(event, HostEvent::Asked { .. }))
    });
    let asked = events
        .iter()
        .find_map(|event| match event {
            HostEvent::Asked { id, method, .. } => Some((*id, method.clone())),
            _ => None,
        })
        .expect("the host asked something");
    assert_eq!(asked.1, "workspace/workspaceFolders");

    // The editor answers, and the answer finds its own question.
    session
        .answer(asked.0, serde_json::json!({ "folders": ["C:/work"] }))
        .expect("the answer is written");

    let events = wait_for(&mut session, |events| {
        answered(events, &Subject::Command("one.go".to_owned())).is_some()
    });
    let run = answered(&events, &Subject::Command("one.go".to_owned())).expect("it ran");
    match run {
        HostEvent::Answer { error, result, .. } => {
            assert!(error.is_none(), "got {error:?}");
            let result = result.expect("the host said what the command did");
            assert!(
                result.to_string().contains("C:/work"),
                "the answer of the editor was in what the command returned: {result}"
            );
        }
        other => panic!("expected an answer, got {other:?}"),
    }
    session.shutdown();
}

#[test]
fn a_host_that_is_gone_is_seen() {
    let mut session = a_session(&["--die".to_owned()]);
    let events = wait_for(&mut session, |events| {
        events.iter().any(|event| matches!(event, HostEvent::Gone))
    });
    assert!(
        events.iter().any(|event| matches!(event, HostEvent::Gone)),
        "the host is gone"
    );
}

/// Loads an extension, so that the host has one to stop.
fn an_extension_is_loaded(session: &mut HostSession) {
    let extension = LoadedExtension::new("one", "C:/ext/one", "./main.js");
    session
        .run_command("one.go", &extension, serde_json::Value::Null)
        .expect("the command is asked for");
    wait_for(session, |events| {
        answered(events, &Subject::Activate("one".to_owned())).is_some()
    });
}

#[test]
fn an_extension_that_is_loaded_is_stopped_before_the_host_is_stopped() {
    // An extension may hold a process of its own: only the host can let go
    // of it, so the editor asks for the stopping first.
    let mut session = a_session(&[]);
    an_extension_is_loaded(&mut session);

    let outcomes = session.shutdown();
    assert_eq!(outcomes.len(), 1, "the extension was asked to stop");
    let outcome = &outcomes[0];
    assert_eq!(outcome.id, "one", "the extension that was loaded");
    assert_eq!(outcome.error, None, "the extension stopped: {outcome:?}");
}

#[test]
fn an_extension_that_cannot_stop_says_why() {
    // The host answers that it could not stop the extension: the editor has
    // to say that out loud, because the extension may still be holding
    // something.
    let mut session = a_session(&["--fail-deactivate".to_owned()]);
    an_extension_is_loaded(&mut session);

    let outcomes = session.shutdown();
    assert_eq!(outcomes.len(), 1, "the extension was asked to stop");
    let error = outcomes[0]
        .error
        .clone()
        .expect("the extension did not stop");
    assert!(error.contains("could not be stopped"), "got {error}");
}

#[test]
fn a_host_that_does_not_know_the_stopping_is_told_so() {
    // An older host does not know the method: the editor does not wait for
    // an answer that will never come, and it says that the extension was
    // not stopped.
    let mut session = a_session(&["--no-deactivate".to_owned()]);
    an_extension_is_loaded(&mut session);

    let outcomes = session.shutdown();
    assert_eq!(outcomes.len(), 1, "the extension was asked to stop");
    let error = outcomes[0]
        .error
        .clone()
        .expect("the extension did not stop");
    assert!(error.contains("no such method"), "got {error}");
}

#[test]
fn an_extension_that_was_never_loaded_is_not_stopped() {
    // Nothing was loaded, so there is nothing to stop: the host is asked to
    // stop, and nothing else.
    let mut session = a_session(&[]);
    wait_for(&mut session, |events| {
        answered(events, &Subject::Handshake).is_some()
    });

    let outcomes = session.shutdown();
    assert!(outcomes.is_empty(), "nothing was loaded: {outcomes:?}");
}

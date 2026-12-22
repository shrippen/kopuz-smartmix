use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::*;

const TOKEN: &str = "s3cret";
const FADES: &str = r#"{"count":2,"results":[
    {"item_id":"a","fade_in_seconds":1.5,"fade_out_seconds":200.25,"duration_seconds":215.0},
    {"item_id":"b","fade_in_seconds":12.5,"fade_out_seconds":null,"duration_seconds":215.0}]}"#;
/// `b` has no fade point: AudioMuse-AI does not know it.
const UNKNOWN: &str = r#"{"results":[{"item_id":"a","fade_in_seconds":1.5,"fade_out_seconds":200.25},
    {"item_id":"b","fade_in_seconds":null,"fade_out_seconds":null}]}"#;
const PLAN: &str = r#"{"type":"beat_mix","start":190.2,"duration":15.4,"middle":7.7,"step":0.05,
    "filters":{"high_hz":4000,"mid_hz":1000,"mid_q":0.7,"bass_hz":200},
    "from":{"gain":0.8,"speed":[1.0,1.0],"volume":[1.0,0.5],"high_db":[0,0],"mid_db":[0,0],"bass_db":[0,-3],"new":1},
    "to":{"gain":1.1,"start":30.1,"speed":[1.0,1.0],"volume":[0.0,0.5],"high_db":[0,0],"mid_db":[0,0],"bass_db":[0,0],"highpass_hz":[100.0,200.0],"continue_from":45.5},
    "info":{"tempo_from":124.0}}"#;

/// A running request; counts the ones dropped, as the host discards them.
struct Job {
    id: usize,
    dropped: Rc<Cell<usize>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.dropped.set(self.dropped.get() + 1);
    }
}

type Answer = Result<(u16, String), Failure>;

/// A host that answers a path once its answer is `ready`; until then
/// the request runs.
#[derive(Default)]
struct Fake {
    sent: RefCell<Vec<Request>>,
    answers: RefCell<HashMap<String, Answer>>,
    running: RefCell<Vec<String>>,
    dropped: Rc<Cell<usize>>,
}

impl Fake {
    fn route(&self, path: &str, status: u16, body: &str) {
        self.answers
            .borrow_mut()
            .insert(path.into(), Ok((status, body.into())));
    }

    fn fail(&self, path: &str, failure: Failure) {
        self.answers.borrow_mut().insert(path.into(), Err(failure));
    }

    /// The answer of `path` is in.
    fn ready(&self, path: &str) {
        self.running.borrow_mut().retain(|held| held != path);
    }

    fn sent_to(&self, path: &str) -> Vec<Request> {
        let url = format!("http://muse.test{path}");
        let sent = self.sent.borrow();
        sent.iter()
            .filter(|request| request.url == url)
            .cloned()
            .collect()
    }
}

impl Net for &Fake {
    type Job = Job;

    fn start(&self, request: &Request) -> Result<Job, Failure> {
        let path = request
            .url
            .trim_start_matches("http://muse.test")
            .to_string();
        self.sent.borrow_mut().push(request.clone());
        self.running.borrow_mut().push(path);
        Ok(Job {
            id: self.sent.borrow().len() - 1,
            dropped: Rc::clone(&self.dropped),
        })
    }

    fn collect(&self, job: Job) -> Result<Result<Reply, Failure>, Job> {
        let path = self.sent.borrow()[job.id]
            .url
            .trim_start_matches("http://muse.test")
            .to_string();
        if self.running.borrow().contains(&path) {
            return Err(job);
        }
        // Collected, so the host holds nothing to discard.
        std::mem::forget(job);
        let answer = self.answers.borrow().get(&path).cloned();
        Ok(match answer {
            Some(Ok((status, body))) => Ok(Reply {
                status,
                body: body.into_bytes(),
            }),
            Some(Err(failure)) => Err(failure),
            None => Ok(Reply {
                status: NOT_FOUND,
                body: Vec::new(),
            }),
        })
    }
}

const FADE: &str = "/api/recording_search/smart_fade";
const TRANSITION: &str = "/api/recording_search/transition";
const SCORE: &str = "/external/get_score";

fn muse(fake: &Fake) -> Muse<&Fake> {
    Muse::new(fake, " http://muse.test/ ", &format!(" {TOKEN} ")).expect("client")
}

/// The fade points are in and the transition is asked.
fn at_transition(fake: &Fake, muse: &mut Muse<&Fake>) {
    fake.route(FADE, 200, FADES);
    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending);
    fake.ready(FADE);
    fake.ready(SCORE);
    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending);
}

#[test]
fn the_first_ask_starts_the_fade_points_and_both_tempos() {
    let fake = Fake::default();
    let mut muse = muse(&fake);

    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending);

    let fades = &fake.sent_to(FADE)[0];
    assert_eq!(fades.method, Method::Post);
    assert_eq!(
        fades.body.as_deref(),
        Some(r#"{"item_ids":["a","b"],"keep_order":true}"#)
    );
    assert_eq!(fades.bearer, TOKEN);
    let scores = fake.sent_to(SCORE);
    assert_eq!(scores[0].query, [("id".to_string(), "a".to_string())]);
    assert_eq!(scores[1].query, [("id".to_string(), "b".to_string())]);
    assert!(fake.sent_to(TRANSITION).is_empty(), "after the fade points");
}

#[test]
fn asking_again_while_it_runs_sends_nothing_new() {
    let fake = Fake::default();
    let mut muse = muse(&fake);

    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending);
    let sent = fake.sent.borrow().len();
    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending);
    assert_eq!(fake.sent.borrow().len(), sent);
}

#[test]
fn the_transition_follows_the_fade_points_with_their_seconds() {
    let fake = Fake::default();
    let mut muse = muse(&fake);
    at_transition(&fake, &mut muse);

    let request = &fake.sent_to(TRANSITION)[0];
    assert_eq!(request.method, Method::Get);
    assert_eq!(
        request.query,
        [
            ("from_id".to_string(), "a".to_string()),
            ("to_id".to_string(), "b".to_string()),
            ("out".to_string(), "200.25".to_string()),
            ("in".to_string(), "12.5".to_string()),
        ]
    );
    assert_eq!(request.timeout, TRANSITION_TIMEOUT);
    assert_eq!(request.bearer, TOKEN);
}

#[test]
fn pending_becomes_the_plan_once_the_transition_is_in() {
    let fake = Fake::default();
    let mut muse = muse(&fake);
    at_transition(&fake, &mut muse);

    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending, "still running");
    fake.route(TRANSITION, 200, PLAN);
    fake.ready(TRANSITION);

    let MuseAnswer::Ready(plan) = muse.mix("a", "b") else {
        panic!("no plan");
    };
    assert_eq!(
        (plan.start, plan.length, plan.entry, plan.step),
        (190.2, 15.4, 30.1, 0.05)
    );
    assert_eq!(plan.bands.bass_hz, 200.);
    assert_eq!(plan.outgoing.bass_db, [0., -3.]);
    assert_eq!(plan.outgoing.highpass_hz, None);
    assert_eq!(plan.incoming.volume, [0., 0.5]);
    assert_eq!(plan.incoming.highpass_hz, Some(vec![100., 200.]));

    let before = fake.sent.borrow().len();
    assert!(matches!(muse.mix("a", "b"), MuseAnswer::Ready(_)), "kept");
    assert_eq!(fake.sent.borrow().len(), before, "not asked again");
}

#[test]
fn a_new_pair_drops_the_pending_one() {
    let fake = Fake::default();
    let mut muse = muse(&fake);

    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending);
    let started = fake.sent.borrow().len();
    assert_eq!(fake.dropped.get(), 0);

    assert_eq!(muse.mix("c", "d"), MuseAnswer::Pending);

    assert_eq!(fake.dropped.get(), started, "all three of a, b discarded");
    let fades = fake.sent_to(FADE);
    assert_eq!(fades.len(), 2);
    assert_eq!(
        fades[1].body.as_deref(),
        Some(r#"{"item_ids":["c","d"],"keep_order":true}"#)
    );
}

#[test]
fn tempos_come_with_the_pair_and_a_zero_or_null_is_none() {
    let fake = Fake::default();
    let mut muse = muse(&fake);
    fake.route(FADE, 200, "{}");
    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending);
    fake.ready(FADE);
    fake.ready(SCORE);
    fake.route(SCORE, 200, r#"{"item_id":"x","tempo":125.5,"key":null}"#);

    assert_eq!(muse.mix("a", "b"), MuseAnswer::Unavailable);

    assert_eq!(
        muse.tempos(&["a".into(), "b".into(), "z".into()]),
        [Some(125.5), Some(125.5), None]
    );

    fake.route(SCORE, 200, r#"{"tempo":0.0}"#);
    let mut other = Muse::new(&fake, "http://muse.test", "").expect("client");
    assert_eq!(other.mix("c", "d"), MuseAnswer::Pending);
    fake.ready(FADE);
    fake.ready(SCORE);
    assert_eq!(other.mix("c", "d"), MuseAnswer::Unavailable);
    assert_eq!(other.tempos(&["c".into()]), [None]);
}

/// The pair's answer after the fade points came back as `status`/`body`.
fn after_fades(status: u16, body: &str) -> MuseAnswer {
    let fake = Fake::default();
    let mut muse = muse(&fake);
    fake.route(FADE, status, body);
    muse.mix("a", "b");
    fake.ready(FADE);
    fake.ready(SCORE);
    muse.mix("a", "b")
}

/// The pair's answer after the transition came back as `status`/`body`.
fn after_transition(status: u16, body: &str) -> MuseAnswer {
    let fake = Fake::default();
    let mut muse = muse(&fake);
    at_transition(&fake, &mut muse);
    fake.route(TRANSITION, status, body);
    fake.ready(TRANSITION);
    muse.mix("a", "b")
}

#[test]
fn what_the_server_cannot_plan_is_unavailable() {
    // A song without fade points, an old instance, a login it refuses.
    assert_eq!(after_fades(200, UNKNOWN), MuseAnswer::Unavailable);
    assert_eq!(
        after_fades(200, r#"{"results":[]}"#),
        MuseAnswer::Unavailable
    );
    assert_eq!(after_fades(404, ""), MuseAnswer::Unavailable);
    assert_eq!(after_fades(503, ""), MuseAnswer::Unavailable);
    assert_eq!(after_fades(401, ""), MuseAnswer::Unavailable);
    assert_eq!(after_fades(200, "<html></html>"), MuseAnswer::Unavailable);
    assert_eq!(after_transition(400, ""), MuseAnswer::Unavailable);
    assert_eq!(after_transition(500, ""), MuseAnswer::Unavailable);
    assert_eq!(
        after_transition(200, "<html></html>"),
        MuseAnswer::Unavailable
    );
}

#[test]
fn a_failed_request_is_unavailable_and_is_remembered() {
    let fake = Fake::default();
    let mut muse = muse(&fake);
    fake.fail(FADE, Failure::TimedOut);
    muse.mix("a", "b");
    fake.ready(FADE);
    fake.ready(SCORE);

    assert_eq!(muse.mix("a", "b"), MuseAnswer::Unavailable);
    let before = fake.sent.borrow().len();
    assert_eq!(muse.mix("a", "b"), MuseAnswer::Unavailable);
    assert_eq!(fake.sent.borrow().len(), before);
}

#[test]
fn keys_come_with_the_tempos_and_half_a_key_is_none() {
    let fake = Fake::default();
    let mut both = muse(&fake);
    at_transition(&fake, &mut both);
    assert_eq!(both.key("a"), None, "no score answered");

    fake.route(SCORE, 200, r#"{"tempo":null,"key":"F#","scale":"minor"}"#);
    let mut known = muse(&fake);
    assert_eq!(known.mix("a", "b"), MuseAnswer::Pending);
    fake.ready(SCORE);
    assert_eq!(known.mix("a", "b"), MuseAnswer::Pending);
    let expected = NamedKey {
        tonic: "F#".into(),
        scale: "minor".into(),
    };
    assert_eq!(known.key("a"), Some(expected.clone()));
    assert_eq!(known.key("b"), Some(expected));

    fake.route(SCORE, 200, r#"{"tempo":120.0,"key":"F#"}"#);
    let mut half = muse(&fake);
    assert_eq!(half.mix("a", "b"), MuseAnswer::Pending);
    fake.ready(SCORE);
    assert_eq!(half.mix("a", "b"), MuseAnswer::Pending);
    assert_eq!(half.key("a"), None);
}

#[test]
fn a_plan_waits_for_the_tempos_still_running() {
    let fake = Fake::default();
    let mut muse = muse(&fake);
    fake.route(FADE, 200, "{}");
    muse.mix("a", "b");
    fake.ready(FADE);

    assert_eq!(muse.mix("a", "b"), MuseAnswer::Pending, "scores still run");
    fake.ready(SCORE);
    assert_eq!(muse.mix("a", "b"), MuseAnswer::Unavailable);
}

#[test]
fn curves_of_unequal_length_or_a_dead_step_are_malformed() {
    assert!(parse_plan(PLAN.as_bytes()).is_ok());
    let bad = |from: &str, to: &str| {
        assert_eq!(
            parse_plan(PLAN.replace(from, to).as_bytes()),
            Err(Error::Malformed),
            "{to}"
        );
    };
    bad(
        r#""speed":[1.0,1.0],"volume":[1.0,0.5]"#,
        r#""speed":[1.0],"volume":[1.0,0.5]"#,
    );
    bad(r#""volume":[0.0,0.5]"#, r#""volume":[]"#);
    bad(r#""highpass_hz":[100.0,200.0]"#, r#""highpass_hz":[1.0]"#);
    bad(r#""step":0.05"#, r#""step":0"#);
    bad(r#""step":0.05"#, r#""step":-1.0"#);
}

/// A real v3.7.4 answer.
#[test]
fn a_real_transition_answer_is_read() {
    let body = include_bytes!("../../tests/fixtures/audiomuse-transition.json");
    let plan = parse_plan(body).expect("plan");
    assert!((plan.step - 0.1).abs() < 0.001);
    assert_eq!(plan.outgoing.speed.len(), 103);
    assert_eq!(plan.incoming.bass_db.len(), 103);
    assert_eq!(plan.incoming.highpass_hz, None);
}

#[test]
fn only_an_http_address_is_taken_and_a_trailing_slash_is_dropped() {
    let fake = Fake::default();
    for url in ["ftp://muse.test", "nonsense", ""] {
        assert!(
            matches!(Muse::new(&fake, url, ""), Err(Error::BadUrl)),
            "{url}"
        );
    }

    let mut open = Muse::new(&fake, "http://muse.test/", "  ").expect("client");
    open.mix("a", "b");
    assert_eq!(fake.sent_to(FADE)[0].bearer, "", "no token, none sent");
}

#[test]
fn no_message_carries_the_address_or_the_token() {
    let errors = [
        Error::BadUrl,
        Error::Unreachable,
        Error::TimedOut,
        Error::Refused,
        Error::Rejected,
        Error::Status(500),
        Error::Malformed,
        Error::NotOffered,
        Error::NoRoom,
        Error::Unknown,
    ];
    for error in errors {
        let message = error.to_string();
        assert!(
            !message.contains("muse.test") && !message.contains(TOKEN),
            "{message}"
        );
    }
}

#[test]
fn statuses_and_failures_map_to_errors() {
    let reply = |status| {
        Ok(Reply {
            status,
            body: b"x".to_vec(),
        })
    };
    assert_eq!(body_of(reply(200)), Ok(b"x".to_vec()));
    assert_eq!(body_of(reply(401)), Err(Error::Rejected));
    assert_eq!(body_of(reply(403)), Err(Error::Rejected));
    assert_eq!(body_of(reply(404)), Err(Error::NotOffered));
    assert_eq!(body_of(reply(503)), Err(Error::NotOffered));
    assert_eq!(body_of(reply(500)), Err(Error::Status(500)));
    assert_eq!(body_of(Err(Failure::Unreachable)), Err(Error::Unreachable));
    assert_eq!(body_of(Err(Failure::TimedOut)), Err(Error::TimedOut));
    assert_eq!(body_of(Err(Failure::Refused)), Err(Error::Refused));
}

fn pair(n: usize) -> Pair {
    (format!("from{n}"), format!("to{n}"))
}

/// Whether the plan of `pair` is still held, not asked for again.
fn pair_is_kept(muse: &mut Muse<&Fake>, pair: &Pair) -> bool {
    muse.mix(&pair.0, &pair.1) == MuseAnswer::Unavailable
}

#[test]
fn the_oldest_pair_falls_out_past_the_limit() {
    let fake = Fake::default();
    let mut muse = muse(&fake);

    for n in 0..KEPT_PAIRS {
        muse.finish(pair(n), None);
    }
    assert!(pair_is_kept(&mut muse, &pair(0)));

    muse.finish(pair(KEPT_PAIRS), None);
    assert!(!pair_is_kept(&mut muse, &pair(0)));
    assert!(pair_is_kept(&mut muse, &pair(1)));
    assert!(pair_is_kept(&mut muse, &pair(KEPT_PAIRS)));
}

#[test]
fn a_pair_finished_again_is_the_newest() {
    let fake = Fake::default();
    let mut muse = muse(&fake);

    for n in 0..KEPT_PAIRS {
        muse.finish(pair(n), None);
    }
    muse.finish(pair(0), None);
    muse.finish(pair(KEPT_PAIRS), None);

    assert!(pair_is_kept(&mut muse, &pair(0)));
    assert!(!pair_is_kept(&mut muse, &pair(1)));
}

fn tempo_of(muse: &Muse<&Fake>, n: usize) -> Option<f32> {
    muse.tempos(&[format!("t{n}")])[0]
}

#[test]
fn the_oldest_tempo_falls_out_past_the_limit() {
    let fake = Fake::default();
    let mut muse = muse(&fake);

    for n in 0..=KEPT_TEMPOS {
        muse.remember_tempo(format!("t{n}"), 120.);
    }

    assert_eq!(tempo_of(&muse, 0), None);
    assert_eq!(tempo_of(&muse, 1), Some(120.));
    assert_eq!(tempo_of(&muse, KEPT_TEMPOS), Some(120.));
}

#[test]
fn a_tempo_remembered_again_is_the_newest_and_updated() {
    let fake = Fake::default();
    let mut muse = muse(&fake);

    for n in 0..KEPT_TEMPOS {
        muse.remember_tempo(format!("t{n}"), 120.);
    }
    muse.remember_tempo("t0".into(), 100.);
    muse.remember_tempo(format!("t{KEPT_TEMPOS}"), 120.);

    assert_eq!(tempo_of(&muse, 0), Some(100.));
    assert_eq!(tempo_of(&muse, 1), None);
}

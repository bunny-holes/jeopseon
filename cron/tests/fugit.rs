//! The answers of fugit 1.11.2, `tests/corpus/fugit.jsonl`, which `tests/corpus/ask.rb` asks it for: of each line how fugit writes it when it reads it, and when it is due next after some moments.

use std::time::{Duration, SystemTime};

use jeopseon_cron::{Error, Line};
use serde_json::Value;

const ANSWERS: &str = include_str!("corpus/fugit.jsonl");

fn at(second: i64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(second.try_into().expect("after 1970"))
}

#[test]
fn a_line_is_read_and_due_as_fugit_says() {
    let (mut lines, mut times, mut wrong) = (0, 0, Vec::new());
    for answer in ANSWERS.lines() {
        let answer: Value = serde_json::from_str(answer).expect("a line of JSON");
        let text = answer[0].as_str().expect("a line of cron");
        let read = Line::read(text);
        lines += 1;
        let said = match answer[1].as_str() {
            None => Err(Error::Unreadable),
            Some(raised) if raised.starts_with("raises") => Err(Error::Failing),
            Some(_) => Ok(()),
        };
        let line = match (read, said) {
            (Ok(line), Ok(())) => line,
            (Err(ours), Err(theirs)) if ours == theirs => continue,
            (ours, theirs) => {
                wrong.push(format!(
                    "{text:?}: {:?}, and fugit {theirs:?} {}",
                    ours.map(|_| ()),
                    answer[1]
                ));
                continue;
            }
        };
        for pair in answer[2].as_array().expect("moments") {
            let from = pair[0].as_i64().expect("a second");
            let ours = line.after(at(from)).ok();
            let theirs = pair[1].as_i64().map(at);
            times += 1;
            if ours != theirs {
                let second = |time: Option<SystemTime>| {
                    time.and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .map(|since| since.as_secs())
                };
                wrong.push(format!(
                    "{text:?} after {from}: {:?}, and fugit {:?}",
                    second(ours),
                    pair[1]
                ));
            }
        }
    }
    let some: Vec<_> = wrong.iter().take(30).collect();
    assert!(
        wrong.is_empty(),
        "{} of {lines} lines and {times} times: {some:#?}",
        wrong.len()
    );
    assert!(
        lines > 2000 && times > 10_000,
        "{lines} lines, {times} times"
    );
}

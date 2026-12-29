//! Holds the scores against what cvss-suite 4.1.3 answers for the same vectors: `tests/corpus/suite.jsonl`, which `tests/corpus/ask.rb` recorded.

use jeopseon_cvss::{Score, Severity};
use serde_json::Value as Json;

fn severity(name: &str) -> Severity {
    match name {
        "None" => Severity::None,
        "Low" => Severity::Low,
        "Medium" => Severity::Medium,
        "High" => Severity::High,
        "Critical" => Severity::Critical,
        other => panic!("{other} is no severity"),
    }
}

#[test]
fn scores_are_those_of_cvss_suite() {
    let mut wrong = Vec::new();
    let mut seen = 0;
    for line in include_str!("corpus/suite.jsonl").lines() {
        let told: Json = serde_json::from_str(line).expect("the corpus is of JSON lines");
        let vector = told["vector"].as_str().expect("each has a vector");
        let own = Score::of(vector);
        let number = |name: &str| told[name].as_f64().expect("a score is a number");
        let is_same = match own {
            Err(_) => told["error"].is_string(),
            Ok(own) if told["error"].is_null() => {
                let same = |one: f64, name: &str| (one - number(name)).abs() < f64::EPSILON;
                same(own.version, "version")
                    && same(own.base, "base")
                    && same(own.overall, "overall")
                    && own.severity == severity(told["severity"].as_str().unwrap_or_default())
            }
            Ok(_) => false,
        };
        seen += 1;
        if !is_same {
            wrong.push(format!("{line}\n  {own:?}"));
        }
    }
    assert!(seen > 1800, "{seen}");
    assert!(
        wrong.is_empty(),
        "{} of {seen}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

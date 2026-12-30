# jeopseon-cvss

Scores of the [Common Vulnerability Scoring System](https://www.first.org/cvss/), versions 2.0, 3.0, 3.1 and 4.0, as the gem
[cvss-suite](https://github.com/cvss-suite/cvss-suite) 4.1.3 reckons them.

```rust
use jeopseon_cvss::{Score, Severity};

let score = Score::of("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H")?;
assert_eq!((score.version, score.overall, score.severity), (3.1, 9.8, Severity::Critical));
# Ok::<(), jeopseon_cvss::Error>(())
```

- The base score, and the score of all that a vector says: with its temporal and environmental metrics up to 3.1, and with its threat and environmental ones in 4.0.
- How severe that is by the words of the standard. A vector of version 2.0 is as severe as its base score is, and is never critical.
- A vector may stand in parentheses in version 2.0. Metrics may come in any order from 3.0 on.

Written here, ported from cvss-suite (MIT, `LICENSE-CVSS-SUITE`), whose answers to 1,900 vectors `tests/corpus` holds.

MIT OR Apache-2.0, and MIT for what is ported.

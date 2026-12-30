# jeopseon-cron

Lines of cron as Ruby programs read them: the syntax of the gem [fugit](https://github.com/floraison/fugit) 1.11.2, and when a line is due next in its time zone.

```rust
use std::time::SystemTime;

use jeopseon_cron::Line;

let line = Line::read("0 9 * * mon-fri Europe/Berlin")?;
let next = line.after(SystemTime::now())?;
# Ok::<(), jeopseon_cron::Error>(())
```

- Five fields, or six with the seconds first, and a time zone at the end: a name of the IANA, `+05:30`, or an abbreviation with its distance, `CET+1`.
- Beside what every cron knows: `mon`, `jan`, `@daily`, the last days of a month (`l`, `-3`), days of the week counted in the month (`fri#2`, `fri#l`) or by
  weeks (`mon%2`), and `&` where both the day of the month and that of the week have to fit.
- A time that a change of the clock leaves out is not due that day, and one that comes twice is due once.

[`jiff`](https://crates.io/crates/jiff) is the calendar and the clock, a Rust implementation; it reads the time zones of the system. The syntax and the reckoning are
ported from fugit and et-orbi (MIT, `LICENSE-FUGIT`), whose answers to 2,600 lines `tests/corpus` holds.

MIT OR Apache-2.0, and MIT for what is ported.

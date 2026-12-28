# jeopseon-ahead

Goes on with what an answer was the last time, while the answer is on its way. Work that asks somebody far away one thing after another, as
what it asks next goes by what it was told, takes one round trip in place of many when the answers are the same as before. A crate of the
[jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_ahead::{Ahead, Known};

let ahead = Ahead::new(&past);
loop {
    // Asks each question by its key: `ahead.knows(key)` is what the last answer was, and `ahead.goes_by(key, &guess, comes)` goes on with
    // that while the answer `comes`.
    let done = work(&ahead).await;
    // Nothing comes of it before every answer is there and is what it was taken for.
    if !ahead.begins_anew().await {
        return done;
    }
}
```

What is known from before is only a guess, never an answer: all that the work goes by in the end was asked after it began. A wrong guess costs
no more than waiting would have, as what came is not asked for again. One work may ask several, such as a database and a file server, and get
answers of several kinds: it has one `Ahead` for all, and nothing is changed anywhere (`Ahead::settle`) before all are there.

It is a Rust implementation written here. It needs no async runtime: whoever uses it sends the questions and has the answers taken. It uses
`futures-util`.

## Licence

MIT OR Apache-2.0, at your option.

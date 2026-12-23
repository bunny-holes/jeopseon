# jeopseon-highlight

Cuts code into tokens to color, as the Ruby gem Rouge 5.1.0 does: its languages, their names and the CSS classes of
their tokens, which are those of Pygments. A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_highlight::Language;

let ruby = Language::named("rb").expect("Rouge knows it");
for token in ruby.lex("def a # b", None)? {
    println!("{:3} {:?}", token.class, token.text);
}
```

It is a Rust implementation written here: Rouge's lexers are data, and the crate runs them. No Ruby is needed. The HTML
around the tokens and the colors are the app's. Code in `addmusick`, `j`, `openedge`, `rocq` and `wollok` may be
unsupported, and in `escape` always is.

`tests/corpus/rouge.jsonl` has Rouge's own demo of each language and the tokens Rouge makes of it, whole and cut in the
middle, and the tests hold the crate to it.

## Licence

MIT OR Apache-2.0, at your option, with what is ported under its own: MIT for Rouge, and BSD-2-Clause for the lexers
Rouge adapted from Pygments (`LICENSE-ROUGE`). Together: `(MIT OR Apache-2.0) AND MIT AND BSD-2-Clause`.

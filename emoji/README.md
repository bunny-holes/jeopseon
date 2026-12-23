# jeopseon-emoji

Emoji by the names people write between colons, such as `:smile:`, and where a text has them, as the Ruby gems
`tanuki_emoji` 0.13.0 and `unicode-emoji` 4.0.4 have it. A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_emoji::{Emoji, find};

let smile = Emoji::named("smile").expect("it is in the index");
assert_eq!(smile.text, "😄");

for place in find(text) {
    println!("{:?}", Emoji::of(&text[place]));
}
```

It is a Rust implementation written here around the gems' data: an index of 3782 emoji with their names, versions and
descriptions, and the pattern that finds one. Finding `:name:` in a text, and how an emoji is shown, are the app's.

`tests/corpus/emoji.jsonl` has what the gems answered for 400 emoji and 900 texts, and the tests hold the crate to it.

## Licence

MIT OR Apache-2.0, at your option, with the data under its own: MIT for the index (`LICENSE-TANUKI-EMOJI`) and the
pattern (`LICENSE-UNICODE-EMOJI`), and Unicode-3.0 for the data of Unicode in them (`LICENSE-UNICODE`). Together:
`(MIT OR Apache-2.0) AND MIT AND Unicode-3.0`.

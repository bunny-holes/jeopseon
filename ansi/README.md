# jeopseon-ansi

What a terminal shows of a text that was written to one, such as the log of a program: its lines as spans of text with their colors. A
crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_ansi::{Style, line};

let mut style = Style::default();
for text in log.lines() {
    let (spans, next) = line(text, style);
    style = next;
    // Each span has its `text`, and its `style` with a `color`, `bright` and `bold`.
}
```

It is a Rust implementation written here, with no dependency. It does the colors, the weight and the carriage return. What moves the
cursor or erases is left out of the text and not done.

## Licence

MIT OR Apache-2.0, at your option.

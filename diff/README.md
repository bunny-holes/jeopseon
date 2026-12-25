# jeopseon-diff

Reads a unified diff of one file line by line: what each line is, its number in the old and in the new text, and what it says. A crate
of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_diff::{Kind, lines};

for line in lines(diff) {
    match line.kind {
        Kind::Added => println!("{:>5} + {}", line.new.unwrap_or_default(), line.text),
        Kind::Removed => println!("{:>5} - {}", line.old.unwrap_or_default(), line.text),
        _ => {}
    }
}
```

It is a Rust implementation written here, with no dependency.

## Licence

MIT OR Apache-2.0, at your option.

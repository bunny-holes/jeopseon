# jeopseon-lanes

Lays the nodes of a graph out in lanes, one row for each: the lane of the node, and the lanes that pass it, come to it and go on from it.
So a list of any length draws its lines a row at a time. A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_lanes::rows;

// The newest first, each with those it came from.
for row in rows(history.iter().map(|node| (node.id, node.parents.iter().copied()))) {
    println!("{}*", " ".repeat(row.at));
}
```

It is a Rust implementation written here, with no dependency.

## Licence

MIT OR Apache-2.0, at your option.

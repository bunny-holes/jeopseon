# jeopseon-qr

A text as a QR code, and its picture as one path for a page or a window to draw. A crate of the [jeopseon](https://jeopseon.xiyo.dev)
family.

```rust
use jeopseon_qr::Code;

let code = Code::of("https://example.com/").ok_or("too long")?;
let (size, path) = (code.size(), code.path());
// A code is dark on light, and has a rim four squares wide around it, whatever is behind it.
let svg = format!(
    r##"<svg viewBox="-4 -4 {0} {0}"><path fill="#fff" d="M-4-4h{0}v{0}h-{0}z"/><path d="{path}"/></svg>"##,
    size + 8,
);
```

It wraps [`qrcodegen`](https://crates.io/crates/qrcodegen), a Rust implementation of ISO/IEC 18004 with no dependency (MIT), whose types
are not in its API.

## Licence

MIT OR Apache-2.0, at your option.

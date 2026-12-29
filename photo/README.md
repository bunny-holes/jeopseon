# jeopseon-photo

Takes out of a photograph what the camera and other programs wrote into it: where and when it was taken, with what, by whom, the small picture
of how it looked before it was cut. What it takes to show it stays: which way is up, how large it is, how many dots there are to an inch. A crate
of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_photo::{Kind, strip};

match strip(Kind::Jpeg, &photograph) {
    Ok(stripped) => keep(stripped),
    // It is broken, and nobody can tell what is in it.
    Err(why) => refuse(why),
}
```

The picture itself is not touched: its bytes are copied as they are, so nothing gets worse. A JPEG gets one short piece of EXIF with these
values alone, laid out as ExifTool 13 lays them out. In a TIFF what goes is taken out of the lists and overwritten with zeros where it was, so
that nothing else has to move.

It is a Rust implementation written here, with no dependency. It works on a file that is in memory, reads and writes nothing, and takes what is in
the file for a claim: every place and every length is looked at before it is used.

## Licence

MIT OR Apache-2.0, at your option.

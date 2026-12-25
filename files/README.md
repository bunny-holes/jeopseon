# jeopseon-files

Replaces a file whole: whoever reads it finds the old one or the new one, whatever ends the app or the computer. A
crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
jeopseon_files::replace("settings.json", r#"{ "language": "ko" }"#)?;
```

`std::fs::write` empties a file before it fills it. When the app is ended in between, half of the person's settings are
left, or nothing. `replace` writes a new file beside the old one, gives it the name once it is whole, and returns when
the disk has both. After a power cut before that it is the old one or the new one.

- The new file is for its owner alone, from its first byte on. It is meant for what belongs to the app: settings,
  tokens, what it remembers. A file of the person's, such as a source file, has permissions and tags to keep.
- A folder that is not there is made.
- Where the path is a link, what it leads to is replaced or made and the link stays, for people who keep their settings
  elsewhere.
- Several may write at once: each writes a file of its own, and the last one counts. Nothing is left beside the file,
  also after an error. What an app leaves there that is ended while it writes, goes with the next write: it can hold a
  token that the person has taken back since.
- On Windows a program that holds the file for a moment, such as a virus scanner, is waited for, a second at most.
- `replace_quickly` does the same for the thread that draws: the file is replaced on return, and a thread behind waits
  for the disk. Only a power cut within that moment can leave it empty or broken. What is saved while the app quits is
  for `replace`: the thread ends with the app.
- `replace_unsynced` is for what can be made again, such as a cache: nobody waits for the disk.

It is a Rust implementation written here, on the standard library, and on Apple's systems on `nix` for one call of
theirs.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).

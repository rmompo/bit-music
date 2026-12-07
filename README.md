# bit-music

A JSON-based music composition format (reusable sound "chunks" chained
across parallel tracks) plus the tools to edit and play it.

The shared contract between all components — the shape of the JSON file —
is documented in [`specs/format.md`](specs/format.md). Logic common to more
than one component lives in reusable libraries under [`libs/`](libs/),
described in [`specs/libraries.md`](specs/libraries.md). Each component
documents its own implementation decisions in its own `specs/` folder.

The demo audio is synthesized from code, not recorded or downloaded: see
[`tools/gen-demo-samples`](tools/gen-demo-samples/) and
[`demos/samples/`](demos/samples/).

Build with the scripts in [`scripts/`](scripts/) (for example
`scripts/build-windows.sh`), or `cargo test --workspace` to run every test.

## Components

### [`bm/`](bm/)
Command-line player, built as the `bm` executable. `bm play song.bm1` plays a
composition (`--non-stop` loops it), `bm export song.bm1 --wav` renders it to a
`.wav`, and `bm check-integrity`, `check-samples` and `check` validate it.
Each of them also takes a `.bmz` package (a composition
bundled with its samples). `bm version` and `bm help` describe the tool. Written in Rust, compiles to a
native executable (Windows and Linux). See [`bm/specs/`](bm/specs/) for
implementation details.

### [`bm-gui/`](bm-gui/)
Graphical player (egui/eframe, Windows and Linux), built as the `bm-gui`
executable: the same shared libraries as `bm`, with a window on top. It opens
a composition and shows its metadata, its samples (each can be auditioned)
and patterns (with a step grid for each pattern) and the arrangement with
per-track mute, and plays it with a transport ribbon and a cursor. It is now
also gaining the ability to *edit* a composition, directly in this same
application — an earlier plan called that a separate `gui-editor` app, but
that idea was dropped in favor of adding editing straight into `bm-gui`.
See [`bm-gui/specs/editing.md`](bm-gui/specs/editing.md) for that roadmap,
and [`bm-gui/specs/`](bm-gui/specs/) generally for implementation details.

### [`tools/`](tools/)
Development tools. `gen-demo-samples` generates the demo audio from code.

## Windows builds

There is no CI workflow at the moment. To build the Windows executables, use
`scripts/build-windows.sh` (and `scripts/package-windows.sh` for a zip).

**The Windows binaries are not code-signed.** Windows 11 Smart App Control can
block them; turn it off in *Windows Security > App & browser control > Smart
App Control settings*, or run them from Windows Developer Mode, to run your
own builds on your own machine.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or
  <http://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this project by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.

The licenses of the third-party libraries this project builds on are listed
in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

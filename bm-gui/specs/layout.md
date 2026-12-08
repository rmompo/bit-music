# bm-gui — layout and MVP scope

Desktop application (Windows, Ubuntu and similar) that opens a `.bm1`
composition or a `.bmz` package, shows its contents and plays it. It is built on the same
shared libraries as the `bm` command-line player, and is gaining editing
on top of that — see [`editing.md`](editing.md).

The executable is **`bm-gui`** (`bm-gui.exe` on Windows), built by the
`bm-gui` package: `cargo build -p bm-gui`, `scripts/build-windows.sh
bm-gui`. The `bm` command-line player is `bm`. The configuration file
keeps the name `bm-gui.json`.

Status: **MVP implemented; editing in progress**. Framework: egui/eframe.
The shared libraries it builds on are described in
`../../specs/libraries.md`.

## Implementation status

- **Done:**
  - Window with a menu bar (see *Menus*); opening a `.bm1` or `.bmz` by dialog, drag and drop, or as the first command-line argument; loading on a background thread; status bar; empty, loading and failed screens. A composition whose samples are missing still opens (with warnings and no audio). The window title is the composition's title, with a trailing `*` while it has unsaved changes.
  - **A** tabs *Metadata* (the default) / *Samples (n)* / *Patterns (n)*. The two lists have one control per row (`[play] [color] name`): clicking anywhere on the row selects it, the play button only plays, and each tab keeps its own selection. Each sample has a **play button** that sounds it once at its original pitch, and each pattern one (both green, like the transport's) that plays it once from its start (with its sample, notes and the composition's tempo); both sound on top of the transport, which is not touched. An element's play button stays disabled while its own preview is sounding, so plays cannot pile up.
  - **B** properties of the selected sample or pattern, in **a single column** with its own vertical scroll: first what is stored in the composition (a sample's id, color, root note and file as declared; a pattern's id and sample, without its steps), then what is calculated (a sample's status, length, frames, sample rate and channels (*Mono* / *Stereo*); a pattern's step count, beats, sounding steps and distinct pitches), then where it is used (*Used by patterns* / *Used in tracks*) and, for a pattern, last, the **step grid** (piano-roll style like a DAW's: every semitone from the start of the lowest octave the pattern uses to the end of the highest one, highest on top, with a keyboard on the left (white keys light, black keys dark and shorter, each with its name such as `C#4`), the rows of the white keys a little lighter than those of the black ones, one column per step, beats shaded and numbered; it scrolls horizontally on its own). A sample's id and color and a pattern's id can be edited (see [`editing.md`](editing.md)). With the *Metadata* tab open, B shows the metadata's `others` instead, sorted by key.
  - **C** arrangement: one row per track, and a step grid where every pattern is a block colored by its sample with its notes drawn inside, translucent at one of three levels (normal, a dimmer one for loop repetitions, the faintest for a muted track), column shading, beat lines, a pinned ruler (column numbers and start times) and pinned track column, shared 2D scroll, zoom slider, and click-to-select a block (which selects the pattern in A and B). Selecting a pattern outlines its blocks in a brighter shade of their own color.
  - **Track header** (the pinned column), always at the top of its row: first the **mute icon button** (speaker / crossed-out speaker, red while muted), a color swatch (the color of the track's first block) and the name; under them, three **view-mode** buttons, *Compact*, *Standard* (the default) and *Full*, chosen per track. The mode sets the height of one semitone's note mark (2, 4 or 16 points; 16 is a row of the properties' piano roll). The preview in a block uses the same full chromatic scale as the step grid (highest pitch on top), every mark in a track has the same height, and the row is as tall as the widest range of pitches among that track's patterns needs (48 points at least, 240 at most; only past that are the marks made thinner, still alike); a shorter range is centered in its block. View modes, mute flags, zoom and volume are not saved: they reset when a composition is opened.
  - **Transport ribbon**, directly under the arrangement: one **play/pause toggle** (it shows what a click will do, and goes back to *play* by itself on stop or at the end), stop, loop (icons with tooltips; the icons are green for play, yellow for pause and red for stop, in darker shades on the light theme), `elapsed / total` and a position slider (dragging seeks). Space toggles play/pause, except while a text field has the focus. It drives the `bm-playback` engine; the mute buttons, Loop and the volume are pushed to the engine every frame. A red **playback cursor** (line plus a marker on the ruler) crosses the arrangement, and the view scrolls to keep it visible while playing. Without an audio device (or without audio because samples are missing) the controls are disabled and the reason goes to the error log; the app still works as a viewer.
  - **Status bar** (the footer), left to right: file, integrity and sample count; then, after a separator that is always there and in all the space left, a red `bug` icon that opens the errors window and, at its right, the **latest error** (red, cut with "…" if it does not fit, full text on hover) — both only while there are errors; then, on the right, the **master volume** (a mute button, then the slider; it affects the transport and the sample previews) and the arrangement **zoom** slider. The mute button shows a speaker, or a crossed-out one while muted; muting sets the volume to 0 and remembers the previous volume, clicking again goes back to it, and dragging the slider above 0 un-mutes too (muted simply means a volume of 0).
- **Menus**: `File` (*New*, *Open*, *Open recent* with the history, *Save*, *Save As*, *Close*, *Export > WAV* and *Export > Package*, *Quit*), `Tools` (*Settings*) and `Help` (*Libraries*, *About*). *New*, *Save*, *Save As* and *Close* are described in [`editing.md`](editing.md). *Export > WAV* (enabled when the composition has audio) asks where to save, proposing `<composition>.wav`, and writes the full mix (the same audio as `bm export --wav`: mutes and volume do not affect it). *Export > Package* (enabled whenever a composition is open, even with missing samples) writes a `.bmz` (see `../../specs/format.md`) and says how many samples had to be left out. Both report success in a modal and failure in the error log. Each **modal** window has its action buttons at the bottom right, under a horizontal line that separates them from the content, and is closed with its buttons, Esc or a click outside. *Quit*, like the window's close button, always asks for confirmation. *Libraries* lists the internal `bm-*` libraries and the direct third-party dependencies with their versions, generated at build time from `Cargo.lock` (`bm-gui/build.rs`), so it always matches what is linked. *About* shows the product ("bit-music bm-gui"), its version, its license (MIT OR Apache-2.0) and a pointer to `THIRD_PARTY_LICENSES.md`.
- **Startup**: the window appears already finished: with the composition given on the command line loaded, and maximized if it was left so (that is done after the first frame: maximizing at creation would show an empty, unresponsive window). On Windows a native **splash** (`splash.rs`: icon, name, *Loading…* and a moving bar, with its own thread so it keeps animating) covers the wait, and the main window stays **cloaked** (invisible) until it has been painted at its final size; it is uncloaked after 20 seconds whatever happens, and before any startup error dialog. Elsewhere there is no splash nor cloaking.
- **Startup log** (temporary diagnostic): `bm-gui-startup.log`, next to the executable and rewritten on every run, records each startup step with its time, the graphics adapter and, on Windows, when the window stops responding.
- **Configuration**: `bm-gui.json`, next to the executable, created with the defaults when missing. It holds only *values*: `settings` (a list of `{key, value}`, typed: numbers and booleans as such) and `lastOpened`, the history of successfully opened compositions (most recent first, absolute paths as `{key, value}`; reopening a file moves it to the top and entries beyond `maxLastOpened` are dropped). Everything else about a setting is defined in `bm-gui/bm-gui.schema.json`, embedded in the executable:
  - `settingType`: `USER` (editable in Tools > Settings) or `SYSTEM` (state the app keeps for itself: window, dividers).
  - `settingTitle`, `settingDescription`, `dataType` (`integer`, `boolean`, `string`) and `controlType` (`input`, `spinner`, `slider`, `checkbox`, `combo`; a `USER` setting needs one, and it must fit the data type: integers take a spinner, slider or combo; text an input or combo; booleans a checkbox; a combo picks one of `enumValue`, whether the values are numbers or text).
  - `values`: `minValue`, `maxValue`, `enumValue` (the choices of a combo) and `defaultValue` (mandatory for `USER`; absent for `windowX`/`windowY`, which have no meaningful default).
  A test checks the schema's coherence. Missing or invalid values (out of limits, wrong type) are reset to their default, or dropped when there is none; text such as `"10"` from older files is accepted; unknown settings are kept. A corrupt file is reported on stderr and in the error log, and left untouched (defaults are used in memory).
- **Tools > Settings** is generated from the schema, in two groups: *Appearance* (`lang`, `theme`) and *Files* (`path`, `maxLastOpened`, and under it the size of the history with a *Clear history* button). Each setting has its title, description, control and a *Restore default* icon button. It edits a copy: **OK** applies and saves it, **Cancel**, Esc or a click outside discards it, and **Reset all to defaults** puts every `USER` setting back to its default (in the copy, until OK). The `USER` settings are: `lang` (combo: `ENGLISH` by default, or `SPANISH`; applied as soon as you press OK), `theme` (combo: `DARK`, `LIGHT` or `SYSTEM`, the default), `maxLastOpened` (combo: 5, 10, 15 or 20; default 10) and `path` (text: the folder every file dialog starts in, empty by default, and ignored when empty or not an existing folder: the system then chooses).
- **Dividers**: `y` (between the left column and C) and `x` (between A and B) can be dragged; they are drawn by the app itself (`layout.rs`) and sized from the stored percentage, not from egui's remembered panel sizes. The positions are the `SYSTEM` settings `tracksWidthPercent` (C's share of the window's width; 75% by default, 50% to 75%) and `tabsHeightPercent` (A's share of the left column's height; 25% by default, 25% to 50%). Their `minValue`/`maxValue` are the percentage limits, and `minPoints` (120) is a floor in points that is **never broken** on either side (it beats the percentages in a small window). The settings of the old layout (`tabsWidthPercent`, `arrangementHeightPercent`) are dropped from an existing file.
- **Window state**: the settings `windowMaximized` (default `true`), `windowX`/`windowY` (optional), `windowWidth` and `windowHeight` record how the window was left, and it opens that way. While maximized only the flag changes, so restoring returns to the last restored geometry. Changes are written about 0.6 s after the last one. Where the system does not report a window position (Wayland), no position is stored and the system places the window.
- **Live oscilloscope**: while a sample or pattern preview sounds, its list row shows the audio being played as a faint trace across the whole row, behind the contents; while the transport plays, each track's cell in the pinned TRACK column shows that track's audio across the whole column, behind the mute button and the name, in the color of the sample of the pattern heard at that moment (nothing for a muted track, or when stopped or paused). Both are the window of audio (about 120 ms) around the current position, read from the audio already in memory (`bm-playback`'s `track_scope` and `preview_scope`); they follow the master volume, and the audio thread is not involved.
- **Languages (i18n)**: every text of the interface is looked up by key in `bm-gui/i18n/en.json` or `es.json` (flat JSON, embedded in the executable; `{name}` placeholders; a missing key falls back to English, then to the key). The language is the `lang` setting and changes live. Texts of the `USER` settings are `setting.<key>.title` / `.description`, and the words of a combo are `value.<key>.<choice>` (each language name is written in its own language). Tests check that both files have the same keys and placeholders, that every key used in the sources exists, and that every user setting is translated. Not translated: the product name, messages that come from libraries (audio device errors, format validation), and startup errors (shown before the configuration is read).
- **Errors**: everything that goes wrong while the app runs is kept in a log, a **stack with the newest on top**: no audio device or an audio stream that fails, a composition that cannot be opened (its central failure screen stays, and it is also logged), a failed new file, save or export, and configuration that cannot be read or saved. An error identical to the one on top is not added again. The footer shows the latest; the `bug` icon opens the **Errors** window, of a **fixed size** (it does not change when errors are removed; the list scrolls vertically): each error is one **row**, a soft card without lines, with its date and time (`DD/MM/YYYY HH:MM:SS`, the system's local time) over its text (as many lines as it needs) and, at the right, an `x-circle` button that removes it, centered vertically on the time and text together; *Clear all* and *Close* are at the bottom right. The log lives while the app is open, is not emptied by opening another composition, and only the user clears it.
- **Application icon**: Phosphor's `file-audio` in white on a rounded blue tile. It is the window and taskbar icon (`assets/icon-128.rgba` at the repository root, set with `with_icon`) and is embedded in the Windows executables, both `bm-gui.exe` and `bm.exe` (`assets/icon.ico`, several sizes, added by each crate's `build.rs` through `assets/windows_icon.rs` with the mingw `windres`; if that is missing the build only warns and the executable has no icon). `scripts/gen-app-icon.py` makes both from a capture of the glyph, which the `BM_GUI_ICON=1` dev aid draws (steps in the script's header); there is no image library involved.
- **Icon buttons** are square (1:1) with the icon centered (`widgets::IconButton`).
- **Icons** come from the Phosphor set (`egui-phosphor`, MIT), registered as a font at startup.
- **Startup errors are never silent.** The Windows release build has no console, so a failure to start (no usable graphics, window creation error) and any panic on the main thread are shown in a native error dialog (and printed to stderr). If the loading thread dies, the app shows a failure instead of "Loading…" forever.
- **Note on time:** the total shown by the transport is the length of the rendered audio, which can exceed the arrangement (the demo's arrangement is 2.5 s, but its piano note keeps ringing and the audio lasts about 4.2 s). The cursor is only drawn while it is inside the arrangement.
- **Next:** click-on-ruler seeking; a follow toggle. Editing has its own roadmap in [`editing.md`](editing.md).
- Tests: pure model tests (pattern grid), headless egui runs of every panel and of the arrangement, and load/state tests.

### Reviewing the UI without a screen

Two environment variables, meant for development only, let the UI be checked or documented without a person looking at the window:

- `BM_GUI_SCREENSHOT=<file.ppm>`: after a few frames, save a screenshot of the window and quit.
- `BM_GUI_SELECT=sample:<id>`, `pattern:<id>` (the uuid works too) or `tab:metadata|samples|patterns`: start with that element selected, or that tab open with nothing selected.
- `BM_GUI_DIALOG=libraries|settings|about|quit|errors`: start with that modal open.
- `BM_GUI_ICON=1`: draw only the icon's glyph, large (see the application icon below).
- `BM_GUI_NO_ERRORS=1`: keep the error log empty (with `BM_GUI_SCREENSHOT`), to see the footer without errors.
- `BM_GUI_VOLUME=<0..1>`: start with that master volume (0 is muted).
- `BM_GUI_LANG=ENGLISH|SPANISH`: force the interface language without touching the configuration.
- `BM_GUI_PREVIEW=sample:<id>` or `pattern:<id>` (or the uuid): start that preview as soon as the composition is open (needs an audio device), to capture the live oscilloscope of a list row.
- `BM_GUI_PLAY_AT=<seconds>`: start playing from that position as soon as the composition is open (needs an audio device), to capture the transport and cursor in action.

To capture the Windows build from WSL, forward the variables with `WSLENV`, for example `WSLENV="BM_GUI_SCREENSHOT/p:BM_GUI_PLAY_AT:BM_GUI_SELECT"` (the `/p` converts the path to a Windows path).

Observation: under WSLg the Wayland connection failed about every second launch (`Io error: Broken pipe`); the same binary was reliable through X11 (`env -u WAYLAND_DISPLAY`).

## Layout

```
+----------------------------------------------------------------------------+
| File   Tools   Help                                                        |   menu bar
+--------------------------+-------------------------------------------------+
| A [Metadata][Samples]    |                                                 |
|   [Patterns]             |                                                 |
|   metadata, or a list    |                                                 |
|   ([>] plays each row)   y   C  tracks                                     |
|   (scroll V)             y   [)] kick   [kickA     ][kickA     ]           |
+-------------x------------y   [-][=][+]                                     |
| B Properties             |   [/] hihat  [hihatA    ][hihatA    ]           |
|   one column             |   [-][=][+]                                     |
|   (scroll V)             |   [)] sax    [saxA       ]                      |
|                          +-------------------------------------------------+
|                          | [>/||] [#] [@]   00:03.2 / 00:04.2  |===o------| |   transport
+--------------------------+-------------------------------------------------+
| song1.bm1 | integrity OK | 5/5 samples | [bug] error… | Vol [--o--] | Zoom  |   status bar
+----------------------------------------------------------------------------+
```

`y` is the vertical divider (between the left column, A + B, and C) and `x` the horizontal one (between A and B); both are dragged with the mouse. **C** takes 75% of the window's width by default, A + B the other 25%; **A** takes 25% of the left column's height, B the other 75%. The transport sits under C only, and the footer and the menu bar run the full width. Each divider is limited by **two floors at once**: no less than a percentage and no less than a number of points, on each side. The percentages are C 50% to 75% of the width (A + B 25% to 50%) and A 25% to 50% of the height (B 50% to 75%); the floor in points is 120, and **it is never broken**: it wins over the percentages when a small window cannot honour both (and if the room cannot hold two floors, it is split evenly). The positions are stored as percentages, so they follow the window when it is resized.

The arrangement has no title of its own: its corner says "Tracks" and holds the same compact / standard / full buttons as each track, which set **every track** at once (one shows pressed only while all tracks are in that mode). Legend: `[>/||]` play/pause toggle, `[#]` stop, `[@]` loop, `[)]` mute (speaker icon; `[/]` = crossed out, muted), `[-][=][+]` the track's compact / standard / full view. The zoom slider lives at the right of the status bar, with the master volume to its left.

## Areas

- **Menu bar**: `File`, `Tools` and `Help`; see *Menus* above.
- **A, tabs**: *Metadata* (default): title, format version, bpm, steps per beat, seconds per step and length (the `others` key/value pairs are shown in B while this tab is open); title, bpm and steps per beat are editable. *Samples* and *Patterns*: lists whose rows are single controls, `[play] [color] name`: a click anywhere on the row selects it (and highlights all of it), except on the play button, which only plays. A sample whose file is missing is shown in red. **Each tab has its own selection**, kept when switching tabs; opening a tab loads Properties for that tab's selection, or *Select an element to see its properties.* when there is none. Vertical scroll.
- **B, properties**: with the *Metadata* tab open, the metadata's `others`; otherwise the detail of what is selected in the open tab (a click on a block in C selects that pattern in the Patterns tab and opens it), in a **single column** with its own vertical scroll.
  - A **sample**: its id, color, root note and file, then its status, length, frames, sample rate and channels, then *Used by patterns*.
  - A **pattern**: its id and sample, then its steps, beats, sounding steps and distinct pitches, then *Used in tracks* (noting repetitions that come from looping) and, last, the **step grid** (which scrolls horizontally on its own).
- **C, arrangement**: one row per track inside a single shared 2D scroll area (vertical and horizontal), so all tracks scroll together, with no title of its own.
  - **Track row** = header (mute, color, name, view mode) + render. The header stays pinned while the render scrolls horizontally. The render shows the track's patterns as blocks.
  - The column **ruler** stays pinned at the top.
- **Transport**, directly below the tracks (under C only, not the full width): play/pause toggle, stop, loop, elapsed/total time and a position (seek) bar over the whole song.
- **Status bar**: file name, integrity result and sample availability summary on the left; the latest error and the errors icon in the middle; master volume and the arrangement zoom sliders on the right.

## MVP scope

- [x] Open a `.bm1` and show metadata, samples, patterns and the arrangement's tracks.
- [x] Play, pause, stop, loop and seek, with a playback cursor moving across the arrangement.
- [x] Mute per track.
- [x] Export to WAV (the same result as `bm export --wav`).
- [x] Report a composition that fails validation with its error message, and flag missing or invalid samples in the lists, the properties and the status bar (the same checks as `bm check`).

Out of scope for the MVP: editing compositions. Now underway, directly in
this application — see [`editing.md`](editing.md).

## Refinements beyond the MVP

Implemented:

- Pattern blocks with width proportional to their steps, colored by sample (the color chips in A act as the legend), notes drawn inside, loop repetitions dimmed, and `null` gaps left empty.
- A view mode per track, dark/light theme, and `.bmz` packages (open and export).
- Horizontal zoom.
- Selection links: clicking a block in C selects its pattern in A and B, and the selected pattern's blocks are outlined.
- A "missing" marker for samples whose file is not usable.
- An empty state when no file is open ("open or drop a .bm1").

Not implemented yet:

- Solo per track (cheap now that each track has its own buffer).
- Highlighting in C the patterns of a sample selected in A.
- Collapsible panels, to give the tracks more room (both dividers can be dragged today).

## After the MVP

- Waveform of the mix.
- Automatic reload when the `.bm1` changes on disk (to be weighed against the editor's unsaved changes).

## Framework and platform notes

- GUI framework: **egui/eframe**. A spike (a minimal eframe window with `cpal` linked) built and ran on Windows (mingw cross-compilation from WSL) and on Linux (Wayland and X11), with about 0.6-1.4 ms of UI CPU per frame for 16,000 unculled rectangles. Electron was analyzed and not chosen for the player; the library split keeps the door open to a different front end later.
- The Windows release build uses the `windows` subsystem, so no console window appears behind the GUI (which is why startup errors go to a dialog).
- **Running the unsigned Windows build:** Windows 11 Smart App Control can block it; turn it off in *Windows Security > App & browser control*, or use Windows Developer Mode, to let it run.
- The file dialogs are the native ones, through `rfd` (Win32 dialog on Windows; on Linux it goes through the desktop portal, so an `xdg-desktop-portal` service must be running).
- **Build gotcha (Windows target):** `wgpu-hal` and `gpu-allocator` must use the same `windows` crate version. `cpal 0.15` pins `windows 0.54`, and cargo may reuse it for `gpu-allocator` (which accepts `>=0.53, <=0.62`), breaking `wgpu-hal`'s DX12 code with "multiple versions of crate `windows`". `Cargo.lock` therefore points `gpu-allocator` to `windows 0.62.2`; if a `cargo update` reverts it, re-point that one entry (or upgrade `cpal`).
- Linux runtime needs the usual desktop libraries (Wayland/X11, Vulkan or GL); no development packages are needed to build.

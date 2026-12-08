# Glossary

The names used for the interface and the musical concepts. They follow what
is common in DAWs (*Digital Audio Workstations*), which varies a little from
one product to another. **Refer to the components by these English names**,
also when writing in another language.

## Interface (`bm-gui`)

| Name | What it is | In the code | Elsewhere |
|---|---|---|---|
| **Menu bar** | `File`, `Tools`, `Help` | `chrome::menu_bar` | |
| **Pool** | The material of the project: the *Metadata*, *Samples* and *Patterns* tabs (area **A** in `layout.md`) | `panels::metadata`, `panels::lists` | Browser |
| **Inspector** | Detail of what is selected (area **B**, "Properties") | `panels::properties` | Detail view |
| **Arrangement** | The song along time, one row per track (area **C**) | `arrangement.rs` | Timeline, Playlist |
| **Ruler** | The row of positions above the arrangement. Today it numbers the arrangement's columns and their times, not bars | `arrangement.rs` | |
| **Track header** | The pinned *Tracks* column: mute, color, name and track height | `arrangement.rs` | |
| **Track height** | *Compact*, *Standard* or *Full* view of a track | `TrackViewMode` | |
| **Clip** | A pattern placed in the arrangement | `bm_timeline::Clip` | Region, Part |
| **Playhead** | The line marking what is sounding | `arrangement.rs` | Cursor |
| **Piano roll** | Notes on the vertical axis, time on the horizontal one | `grid::draw_pattern_grid` | |
| **Transport bar** | Play/pause, stop, **loop**, time and seek bar | `transport::show` | |
| **Status bar** | File, integrity, errors, **master volume** and zoom | `chrome::status_bar` | |
| **Oscilloscope** | The live waveform behind a track header or a Pool row. Not a *spectrum analyzer*, which shows frequencies and does not exist here | `widgets::paint_scope_multi` | |

```
+------------------------------------------------------------------------------+
| Menu bar                                                                     |
+------------------------+-----------------------------------------------------+
| Pool                   | Arrangement                                         |
| [Metadata] [Samples]   | Tracks   [-][=][+] | 1  0:00    | 2  0:01   (Ruler) |
| [Patterns]             |--------------------+------------+----------------   |
|  > # kick              | [)] # kick         |[kickA     ]|[kickA     ]  :    |
|  > # snare             |     [-][=][+]      |           (Clips)         :    |
|  > # sax               | [)] # sax          |[saxA                   ]  :    |
+------------------------+     [-][=][+]      |            |    (Playhead):    |
| Inspector              |   (Track header)   |            |              :    |
|                        |--------------------+------------+----------------   |
|  C5 |  . . # . |       | Transport bar                                       |
|  B4 |  . # . . |       | [>/||] [#] [@]   00:03.2 / 00:04.2  |====o------|   |
|  (Piano roll)          |                                                     |
+------------------------+-----------------------------------------------------+
| Status bar: file | integrity | samples      Master vol [--o--]  Zoom [-o--]  |
+------------------------------------------------------------------------------+
```

## Musical concepts

| Name | Meaning |
|---|---|
| **Sample** | A recorded sound: the resource |
| **Pattern** | A template saying which notes a sample plays, and when |
| **Clip** | One use of a pattern in the song |
| **Track** | A lane playing clips one after another, in parallel with the other tracks |
| **BPM** | Beats per minute: the speed of the song |
| **Beat** | The pulse one would tap along with |
| **Step** | The smallest slot of a pattern; a beat is split into *steps per beat* |

## Usual in DAWs, not in `bit-music` yet

**Mixer** (one volume per track), **Solo** (hear a single track), a ruler in
**bars** (groups of beats), **effects** and **plugins**.

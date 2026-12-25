# aleph-rust

A demo of [Aleph](https://github.com/macedotavares/aleph)'s outliner in Rust and [egui](https://github.com/emilk/egui).

It opens a real Aleph workspace, the same folder of `.org` files, and edits it. It is a demo and not a replacement: most of Aleph isn't here (see below).

![The outliner, with a link being typed](docs/outliner.png)

## Run it

You need Rust 1.93 or later.

```
cargo run --release                  # a sample workspace, a copy your edits stay in
cargo run --release -- ~/some/folder # a workspace of your own; try a copy first
```

`Ctrl+K` finds nodes and actions. In a row: `Enter`, `Tab`, `Shift+Tab`, `Ctrl+Shift+Up/Down`, `Alt+Enter` for a note, `@` for a link or a day, `#` for a tag, `[] ` for a task, `Ctrl+Enter` to tick it, `Ctrl+Z` to undo. A click on a bullet folds it, a double click opens it, a drag moves it.

## What is measured

On one Linux machine, 2026-12-25, on a software-rendered virtual display. Memory is PSS, all processes added.

| | aleph-rust |
| --- | --- |
| Memory, a small workspace | 52 to 82 MB |
| Memory, 48,400 headings | 125 MB |

The Rust side alone, on the 48,400 headings (`cargo run --release --example measure -- FOLDER`):

| | |
| --- | --- |
| Read and index the folder | 72 ms |
| Search every node | 36 ms |
| A character typed, and its frame laid out | 0.15 ms |
| A frame of the Library, 9,000 pages in one list | 5 ms |

The frame times are egui's own work and leave out the GPU's.

## What is checked

- **It reads what Aleph reads.** `tools/oracle.mts` runs Aleph's TypeScript parser over Aleph's own test corpus and a file of odd cases, and the Rust reader has to agree on all 188 headings.
- **It keeps every byte it wasn't asked to change.** Headings hold the lines they were read from, and a save joins them again.
- **Any edits read back.** 120 random runs of 40 edits: the saved files have to read back as the same outline, and undo has to return the first bytes.
- **It never writes over another program's change.** Yours goes in a file beside it, and the window says so.
- **The keyboard and the pointer**, through the whole app: carets around links, wrapped lines, input methods, paste, folding, following.

Checked once by hand: Aleph opened a folder this program had edited and took every edit, filing a new tagged task in its Library by its own rules.

## What is here, and what isn't

Here: the Notebook, day pages and the Calendar, the Library, Tags, node pages with their fields and mentions, notes, tasks, code and quote blocks, nodes in several places, inline markup, search nodes (by text, tag, task and some relations), a simple Graph, undo, autosave, reload when a file changes, light and dark.

Not here: editing fields, templates, formulas, trails, the Map, History, the Trash (a deleted row is only in undo), devices in step, semantic search, attachments, publishing, cards, the filters and sorts of a list, code highlighting.

Hard parts a real port would meet:

- **Text.** egui 0.35 lays out no right-to-left text and draws emoji in one color. Scripts missing from the fonts it ships show as boxes; egui 0.37 adds fallback to the system's fonts, and needs Rust 1.95.
- **Web content.** Embeds, the PDF viewer and the map are browser parts today and would each need a native one.
- **Size.** Aleph's desktop app is about 219,000 lines, tests aside. Roughly 100,000 of those are the main process, where a port could start: that code has no interface, and its tests and files say what right is.

## The code

- `crates/aleph-core`: the files, the outline, its edits and undo, search. No interface.
- `crates/aleph-desktop`: the window, on eframe with OpenGL.
- `tools/headless.sh`: runs the app where nobody sees it.

## License and credits

GPL-3.0-or-later, as Aleph is: see [LICENSE](LICENSE). The file format, the design and its colors, and the rules this code follows are from Aleph, by Miguel Tavares, and so are the test files in `crates/aleph-core/tests/fixtures/corpus`.

Fonts, under the SIL Open Font License: [Geist and Geist Mono](https://github.com/vercel/geist-font), and [Source Serif 4](https://github.com/adobe-fonts/source-serif). Their licenses are in `crates/aleph-desktop/assets/fonts`.

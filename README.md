# aleph-rust

[Aleph](https://github.com/macedotavares/aleph)'s outliner in Rust and [egui](https://github.com/emilk/egui).

It opens a real Aleph workspace, the same folder of `.org` files, and edits it. It isn't a replacement: [some of Aleph is missing](#what-is-here-and-what-isnt), and nobody has lived in it yet.

![The outliner, with a link being typed](docs/outliner.png)

| | |
| --- | --- |
| ![A list, grouped by one property and sorted by a formula](docs/list.png) | ![The Map](docs/map.png) |
| ![The Graph](docs/graph.png) | ![The first start, on Linux](docs/welcome.png) |

## Run it

[Downloads](https://github.com/sandbranch/aleph-rust/releases/latest) are there for Linux (x86-64), macOS (Apple silicon) and Windows (x86-64).

For Linux there are three, and they hold the same program. It needs glibc 2.35 or later, which Debian 12 and Ubuntu 22.04 have.

- The `.deb`, for Debian, Ubuntu and what is made from them: `sudo apt install ./aleph-rust_*_amd64.deb`. It puts Aleph (Rust demo) in the menu.
- The AppImage, for other Linux systems too: `chmod +x aleph-rust-*.AppImage`, then start it. Nothing is installed.
- The `.tar.gz`, to unpack yourself.

The first start asks for a workspace: a new one, a folder you have, or a sample to look around in, a copy that your edits stay in. After that it opens the one you had last.

They aren't signed with a developer's certificate, so macOS and Windows warn before the first start. History needs git.

To build it you need Rust 1.93 or later. The first build takes some minutes.

```
cargo run --release                  # asks where your workspace is, or shows you a sample
cargo run --release -- ~/some/folder # a workspace of your own; try a copy first
```

GitHub Actions builds it and runs its tests on Linux, macOS and Windows. A person has only used it on Linux. On a Mac it needs Apple silicon: the runtime for the model comes ready-made for that alone.

`Ctrl+K` (`Cmd+K` on a Mac) finds nodes and every action. In a row: `Enter`, `Tab`, `Shift+Tab`, `Ctrl+Shift+Up/Down`, `Alt+Enter` for a note, `@` for a link or a day, `#` for a tag, `[] ` for a task, `=` for a formula, `name::` for a field, ` ``` ` for code, `*bold*` and `Ctrl+B` for bold, `Ctrl+Enter` to make a task and tick it, `Ctrl+Z` to undo. A click on a bullet folds it, a double click opens it, a right click lists what can be done, a drag moves it, and with `Alt` held puts it in one more place. `/` lists what a row can do too.

### With an AI app

```
aleph-rust --mcp ~/some/folder
```

lets an app that speaks the [Model Context Protocol](https://modelcontextprotocol.io) search, read and change a workspace. Settings, Connections has the lines to copy. It needs no Node, and no window open.

Scripts reach the same tools over HTTP while a window is open, once Settings, Connections lets them: `curl -H "Authorization: Bearer TOKEN" -d '{"query":"boat"}' http://127.0.0.1:7316/tools/search`. The addresses and answers are those of Aleph's local API.

## The model, smaller

Search by meaning, Related and Trails use [bekko](https://huggingface.co/hotchpotch/bekko-embedding-v1-a25m), by Yuichi Tateno. It is packed in one file:

| | aleph-rust's |
| --- | --- |
| On disk | 40.9 MB, one file |
| Memory after one text | 61 MB (Rust) |
| The right passage for a question, in six languages | 89.4 |
| The same on harder searches, in English and Swedish | 62.5 |

The last two are nDCG@10, out of 100. The file is rounded hard: the word table to a byte for every three or six numbers, the network to 4 bits. The table is read from the file as it is needed, where the runtime would hold a copy of it. How it is done is in `tools/slim_model.py` and `crates/aleph-meaning`.

Another model has its own idea of near, so the limit Aleph set for Related and Trails, 0.88, is 0.55 here. That lets about as many strangers through; still, the two apps won't always list the same nodes. The program fetches the file when you first ask for it, and nothing you write leaves the computer. [More about the model](models/README.md).

## What is measured

On one Linux machine, on a software-rendered virtual display, on 2026-12-26. Memory is PSS, all processes added. Of the 110 MB, 41 are the system's graphics driver and its compiler (Mesa, LLVM), drawing in software there.

| | aleph-rust |
| --- | --- |
| Memory, a small workspace | 110 MB |
| Memory, a large workspace | 160 MB (58,424 headings) |
| Memory while the model reads your nodes | about 200 MB, given back a minute later |

The Rust side alone, on the 58,397 headings `tools/big_workspace.py` makes, with other work running on the machine (`cargo run --release --example measure -- FOLDER`):

| | |
| --- | --- |
| Read and index the folder | 104 ms |
| Find a node by its words | 20 ms |
| A character typed, and its frame laid out | 0.3 ms |
| A frame of the Library, 9,000 pages in one list | 6 ms |
| The Graph, opened | 200 ms, then 9 ms a frame |
| The Map, opened | 29 ms, then 3 ms a frame |

The frame times are egui's own work and leave out the GPU's.

## What is checked

- **It reads what Aleph reads.** `tools/oracle.mts` runs Aleph's TypeScript parser over Aleph's own test corpus and a file of odd cases, and the Rust reader has to agree on every heading.
- **It finds what Aleph finds.** `tools/queries.mts` asks Aleph's own search the same questions, views included.
- **Its formulas come to what Aleph's come to.** Of the 480 formulas in Aleph's corpus, 479 are run by both and compared; the last asks about a node the corpus doesn't have (`tools/formulas.mts`).
- **It builds a tag's texts as Aleph does.** `tools/built.mts` has Aleph build 13 rows from each of 23 formulas, and the files have to hold the same.
- **It writes Markdown as Aleph does.** `tools/export.mts` has Aleph export the corpus's nodes and 658 cases of marks and signs.
- **It reads an article as Aleph does.** `tools/article.mts` runs Aleph's own reading over invented pages.
- **It shares a folder's History with Aleph.** `tools/history.mts` has the two take turns on one folder, and keep versions at once: each finds every version of the other.
- **It finds the ways between two nodes that Aleph finds.** `tools/trails.mts` asks Aleph's own search 160 questions, near in meaning and not, and the paths, their costs and their words have to be the same.
- **It keeps every byte it wasn't asked to change.** Headings hold the lines they were read from, and a save joins them again.
- **Any edits read back.** Random runs of edits: the saved files have to read back as the same outline, and undo has to return the first bytes.
- **It never writes over another program's change.** When a file was changed there and here, both sets of changes are put in it row by row, and a row that says something else in each keeps both texts. 300 random pairs of edits run with the tests (20,000 were run once): either side comes to the same files, and nothing written is lost. A file that can't be read is left alone, and yours goes beside it.
- **An AI app changes only what it says.** Each tool is run against a small workspace and the files read afterwards; one that fails has to leave every file as it was. The official Python client has been run against it too.
- **It reads and writes a line as Aleph does.** `tools/inline.mts` has Aleph read and write 3,000 lines of links, emphasis and code, and type 300 more; the Rust side has to give the same (`crates/aleph-core/tests/inline.rs`).
- **Nothing pressed breaks it.** Keys, letters, clicks, drags, pastes and actions at random, into the whole app on a copy of the sample: nothing may crash, and the files have to hold what the window shows. Four runs go with the tests; 1,200 were run once, and 150 with egui's own checks on.
- **The keyboard and the pointer**, through the whole app: carets around links, wrapped lines, input methods, paste, folding, views, History, the Map.

## What is here, and what isn't

Here: the Notebook, the Calendar with its days, months and years, the Library, tags with their fields, templates and colors, properties and their options, notes, tasks, dates picked on a calendar or typed in words, repeating tasks, code with highlighting, quotes, images and attached files, nodes in several places, icons and emoji in color, link labels and addresses to edit, a bar of styles over chosen words, a viewer for pictures, previews of web links once you ask for them, a tag put in another's place, headings for what names a node in a field, unlinked mentions, text built from a tag's formula, formulas that list nodes, a picker for formulas, trails ("Connect to…" finds the ways between two nodes, and Keep keeps one), export to Markdown and Word, quick capture (Ctrl+Alt+Space from any program opens a small window whose row lands in today), a tag a tag's children take, a sidebar whose pins and recent nodes open in place, PDFs read in the window (find, thumbnails, passages clipped as quotes that lead back to their place), web pages kept as pages of your own (the article as rows, a copy in one file that runs nothing, the Wayback Machine if you ask), a side pane for a second page, search nodes with their rules, lists sorted, grouped, filtered, and laid out as cards, tabs or a document, formulas, mentions, Related, search by meaning, the Graph, the Map with its streets (OpenFreeMap's vector tiles, the ones Aleph draws, asked for only after you say yes, and kept to be drawn again offline), History and Restore (the versions travel in the folder, in the same monthly bundles Aleph writes), the Trash, tabs, favorites, writing mode, several windows, `/` for what a row can do, undo, autosave, reload when a file changes, Settings (colors, text size, page width, the sidebar's lists, a tag for every year, month and day, a comma for decimals, spellcheck, where a note was made, continuous scrolling, your own shortcuts, unused files), light and dark.

Not here: Aleph's own way of keeping devices in step, embedded videos. Aleph's own publishing isn't built yet either.

Simpler than Aleph's:

- **The Map** leaves out road numbers and airports' names.
- **Settings** are kept where Aleph keeps them, in `.aleph/settings.json`, and what this app doesn't know there stays as it was.
- **PDFs** are drawn by a library in Rust, with no browser. One with a password can't be opened. Forms are shown and can't be filled in, as in Aleph.
- **Videos** on the web show as a card, not as a player.
- **A kept web page** is read as its site sends it. Aleph reads it as a browser draws it, so a page its own scripts write comes out empty here, and there is no picture of the page.
- **AI apps** reach a workspace with Aleph's 22 tools, by the same names and words. They work on the folder itself, with the window open or not. What an app writes can't be undone in the window: History has how it was.
- **Quick capture's key** works from other programs on Windows, macOS and X11. Wayland gives no program a key of its own, so there it works in this app's window.

Hard parts a real port would meet:

- **Text.** egui 0.35 lays out no right-to-left text: Arabic and Hebrew words read as they should, but the words of a sentence run from left to right. It draws emoji in one color, so this app paints them itself from the system's emoji font; Windows's holds no pictures, and there they stay in one color. Letters the program's fonts lack, as of Japanese or Hindi, come from the system's fonts, looked up when a text first has them.
- **Web content.** Embeds, such as videos, are browser parts today and would need a native one. The PDF viewer and the street map have theirs here.
- **The phone.** Aleph's iPhone app never reads the Org files: it reads a copy the desktop writes beside them, and leaves each note it takes as a small file for the desktop to put in its day. Both halves are here, off until Settings › Storage turns them on for a workspace. The copy is held, node by node, to the one Aleph's own code writes of the same five invented workspaces. Aleph also puts in it the icons and previews of web pages, and guesses the language of a code block that names none; this one doesn't. It hasn't been tried with a real phone.
- **Sync.** Two computers that share a folder through a sync service have their edits merged by row here, the copies such a service leaves behind included. Aleph does more: each device logs its edits in a document of its own, with Loro, and one computer at a time writes the files. Loro is written in Rust, but the document has some twenty kinds of record that have to match Aleph's exactly, or a device would take back what another wrote. That part hasn't been tried here.

## The code

- `crates/aleph-core`: the files, the outline, its edits and undo, tags and fields, search, views, formulas, History. No interface.
- `crates/aleph-meaning`: the model.
- `crates/aleph-desktop`: the window, on eframe with OpenGL.
- `tools`: what asks Aleph for its answers, what packs the model and the world, and `headless.sh`, which runs the app where nobody sees it.

## License and credits

GPL-3.0-or-later, as Aleph is: see [LICENSE](LICENSE). The file format, the design and its colors, and the rules this code follows are from Aleph, by Miguel Tavares, and so are the test files in `crates/aleph-core/tests/fixtures/corpus` and the formula corpus.

- The model: [bekko-embedding-v1-a25m](https://huggingface.co/hotchpotch/bekko-embedding-v1-a25m), by Yuichi Tateno, made from [mmBERT-small](https://huggingface.co/jhu-clsp/mmBERT-small), by JHU-CLSP, both under the MIT License. Its list of words is that of Google's [Gemma 2 tokenizer](https://github.com/google/gemma_pytorch), under the Apache License 2.0. It runs on [ONNX Runtime](https://github.com/microsoft/onnxruntime), by Microsoft, under the MIT License.
- PDFs: [hayro](https://github.com/LaurenzV/hayro), by the Hayro Authors, under the MIT or Apache-2.0 License.
- Reading an article: [dom_smoothie](https://github.com/niklak/dom_smoothie), by Mykola Humanov, under the MIT License, after Mozilla's [Readability](https://github.com/mozilla/readability).
- The Map: made with [Natural Earth](https://www.naturalearthdata.com), which is in the public domain. Its streets: © [OpenMapTiles](https://www.openmaptiles.org/), data from © [OpenStreetMap](https://www.openstreetmap.org/copyright), served by [OpenFreeMap](https://openfreemap.org).
- The Map's search of the world: [Photon](https://photon.komoot.io), run by komoot, and [Nominatim](https://nominatim.org), run by the OpenStreetMap Foundation, both on OpenStreetMap's data and asked only once you say so.
- Spellcheck: [spellbook](https://github.com/helix-editor/spellbook), by Michael Davis, under the Mozilla Public License 2.0. It reads the system's dictionaries, or one fetched from [wooorm/dictionaries](https://github.com/wooorm/dictionaries), each under its own license.
- Fonts, under the SIL Open Font License: [Geist and Geist Mono](https://github.com/vercel/geist-font), and [Source Serif 4](https://github.com/adobe-fonts/source-serif). Their licenses are in `crates/aleph-desktop/assets/fonts`.
- Icons: Microsoft's [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons), under the MIT License, as Aleph uses them. `tools/icons.py` makes a font of them.

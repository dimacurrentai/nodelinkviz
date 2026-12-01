# nodelinkviz

Layered orthogonal layout for node-link diagrams, in Rust, with a WebAssembly build for the browser.

You give it cards, each with an id and a size, and arrows from one card to another. It returns where each card goes and the path of each arrow: horizontal and vertical runs joined by quarter-circle bends. Drawing the result is up to the caller; [`demo/`](demo) is a browser page that does it.

## The layout

- **Lanes.** Cards sit in lanes that run left to right, or in rows with `direction: "TB"`. Each card keeps its own size. A card goes one lane past its longest incoming path, after the edges that close a cycle are set aside.
- **Order.** Barycenter sweeps order the cards in each lane. The lanes are then placed twice: stacked on their middles, and with each card moved onto the middle card it points at, so a tree fans out from its root. The placement whose wires cross less wins, then the one with less wire.
- **Search.** On a chart of at most 40 cards, the layout also tries other orders of each lane and other gaps for the wires that skip a lane, and routes every plan it tries. When the combinations are few it tries them all; otherwise it climbs from the best plan by single swaps and moves. The kept drawing has the fewest wire pieces through a card, then the fewest crossings, then the fewest bends, then the least wire, and a tie keeps the barycenter order. The number of plans shrinks as the chart grows, so a 40-card chart still lays out in well under a second.
- **Sides.** A lane that sends arrows onward is flush on the right, and the last lane is flush on the left, so arrows leave and arrive on straight edges. One arrow on a side sits on its midline; several spread evenly around it, in the order of the cards they run toward. A card shifts up or down, short of its neighbors, when that makes a wire horizontal.
- **Gutters.** Between two lanes, the vertical runs take the left-to-right order with the fewest crossings that a local search finds. Close bends nest around one center, and a wider gap shares one spine clear of the card's rounded corner.
- **Skipped lanes.** A wire that skips a lane passes through the gap nearest its target. Where it already runs outside every card, it keeps one straight channel.
- **Backward wires** run in the margin above or below the cards, whichever crosses fewer wires, and so do wires between cards in one lane. A loop wraps the card's corner, or hangs under the card when that side is busy.

The steps are the published layered method (Sugiyama et al.). The code is original and contains no source from the Eclipse Layout Kernel.

## Rust

```rust
use nodelinkviz::{layout, Edge, Node, Options};

let nodes = vec![
    Node { id: "a".into(), width: 120.0, height: 64.0 },
    Node { id: "b".into(), width: 120.0, height: 64.0 },
];
let edges = vec![Edge { id: "ab".into(), source: "a".into(), target: "b".into() }];
let laid = layout(&nodes, &edges, &Options::default()).unwrap();
```

| Option | Default | |
|---|---|---|
| `node_gap` | 36 | space between cards in one lane |
| `lane_gap` | 60 | space between lanes |
| `edge_gap` | 14 | space between parallel wire runs |
| `node_radius` | 10 | card corner radius, at most half the shorter side |
| `bend_radius` | 14 | wire bend radius |
| `sweeps` | 4 | barycenter passes |
| `direction` | `LR` | `LR`, `TB` (or `UD`), `RL`, or `BT`, as Graphviz `rankdir` names them |
| `search` | `true` | try other arrangements on a chart of at most 40 cards |

`TB` is the `LR` layout of the same cards with width and height swapped, turned on its side: lanes become rows, and arrows leave the bottom and enter the top. `RL` and `BT` are mirror images.

The result's origin is the top-left corner of the drawing. Each card has `x`, `y`, `width`, `height`, and `radius`. Each edge's `segments` start at the wire's first point. A `line` runs straight to its point; an `arc` is the quarter circle to its point around `(cx, cy)`.

## JSON

`layout_json` takes and returns JSON. Ids and sizes are required. Options are optional and use camelCase.

```json
{
  "nodes": [
    { "id": "a", "width": 120, "height": 64 },
    { "id": "b", "width": 120, "height": 48 }
  ],
  "edges": [{ "id": "ab", "source": "a", "target": "b" }],
  "options": { "laneGap": 60, "direction": "TB" }
}
```

## WebAssembly

The `wasm` feature exports `layout_json` to JavaScript as `layoutJson`. The crate pins `wasm-bindgen` 0.2.130, and the CLI must be the same version:

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --root target/tools
cargo build --release --target wasm32-unknown-unknown --features wasm
target/tools/bin/wasm-bindgen --target web --out-dir pkg \
  target/wasm32-unknown-unknown/release/nodelinkviz.wasm
```

```js
import init, { layoutJson } from "./pkg/nodelinkviz.js";

await init();
const laid = JSON.parse(layoutJson(JSON.stringify(spec)));
```

## Demo

```bash
./demo/build.sh
python3 -m http.server -d demo 8731   # then open http://127.0.0.1:8731/
```

`demo/build.sh` writes two files to `demo/pkg`: `nodelinkviz.wasm`, the layout, and `nodelinkviz.js`, its loader. They are all another page needs to call `layoutJson`; `demo/caller.js` shows how to draw the result. The build uses `target/tools/bin/wasm-bindgen` when it exists, and `wasm-bindgen` from `PATH` otherwise.

The page measures each title, asks for the layout, and draws it as SVG. It keeps each layout in `localStorage`, so the same diagram opens without laying it out again.

- Drag the empty pane to pan. **−** and **+** zoom around the middle, and a trackpad pinch or Ctrl/⌘ with the wheel zooms around the pointer. **fit** fits the drawing to the pane, and it stays fitted through resizes.
- **→ LR** / **↓ TB** switches the direction, and the page remembers it.
- In full screen, two fingers or the wheel pan the drawing, and Shift turns a vertical wheel sideways.
- Hovering a card or an arrow lights what it touches and dims the rest.

`./demo/standalone.sh` packs the same page into one file, `demo/nodelinkviz.html`, with the stylesheet, scripts, and Wasm inlined. It opens from disk without a server. The packer expects `demo/caller.js` to start with `import init, { layoutJson } from "./pkg/nodelinkviz.js";` and to call `await init();`, and it stops without writing if either line changes.

## Downloads

[GitHub Actions](.github/workflows/build.yml) checks formatting, runs Clippy and the tests, and builds `nodelinkviz.wasm`, `nodelinkviz.js`, and `nodelinkviz.html` on every push to `main` and every pull request. Each run keeps them as the `nodelinkviz` artifact. A tag that starts with `v` also publishes them as a release, so the newest files are at `https://github.com/dimacurrentai/nodelinkviz/releases/latest/download/<file>`.

## Tests

```bash
cargo test
```

## License

[MIT](LICENSE)

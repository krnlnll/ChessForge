# Wave 8 report: black-and-white look, Engine Lab views, faster search

Rust tests: 152 pass, 5 ignored (benchmarks and engine matches for CI). UI tests: 19 pass.
Each part below was checked in the real app over WebView2 remote debugging with a clean console.

## 1. Black and white by default, drawn at random

- New black-and-white presets: backgrounds **Ink**, **Newsprint**, **Carbon**; buttons **Ink block**,
  **Soft**; boards **Charcoal**, **Ink**, **Slate**.
- First launch draws one combination of background, buttons, board and piece set from the
  black-and-white family and keeps it (three fresh launches gave carbon/pill/slate,
  newsprint/pill/charcoal, grayscale dark/soft/paper). Themes → "Random black and white" draws again.
  Existing users keep their look.
- Test: every family member exists, the draw reaches all of them, dim text ≥ 4.5:1, coordinates on
  dark squares ≥ 3:1.

## 2. Engine Lab

- **Views** above the notes: Graph, **Thought flow**, **Search in 3D**, **What each switch is worth**.
- **Thought flow**: for each finished depth, the move chosen, the next two candidates and their
  scores, nodes and time, and one plain sentence (first idea / changed its mind / re-checked /
  found more / looks less good / confirms). A chart of the chosen move's score per depth, with the
  other candidates as dots and changes of mind marked. The expected line is written in SAN.
- **Search in 3D**: depths are rows going away, each move considered is a lane, height is its score
  relative to the search's range; a path joins the chosen move of each depth (a turn is a change of
  mind) and a bead runs along it. Drag or arrow keys to turn; still under reduced motion. three.js
  loads only when this view opens.
- **What each switch is worth**: the test positions searched with everything on and once with each
  switch off (depth 5–7), with time ratio and how often the same move was chosen.
- Graph: notes start grouped by folder and labels get more room sideways, so they no longer overlap.
- "Maximum speed" profile: every switch, several threads, 64 MB table (Auto-tune confirms per machine).
- The core now records every iteration of the search (`SearchResult.iters`, `LastSearch.thoughts`).

## 3. Faster search (four new switches)

| Switch | What it does |
|---|---|
| Reverse futility pruning | near the leaves, a position far above beta is cut at once |
| Late move pruning | at the last three plies, late quiet moves are not searched |
| Internal iterative reduction | no remembered best move: one ply shallower |
| History malus | quiet moves that failed before the cutoff move lose ordering credit |

Benchmark to depth 8 on the test positions (`bench_report`):

| Search | Nodes | ms |
|---|---:|---:|
| Default now | 504,244 | 1,027 |
| Without the four new switches | 1,298,973 | 2,347 |
| Classic | 39,075,989 | 46,055 |

Strength (`wave8_prunings_hold`, 16 games, 80 ms a move): the new search scored **13/16** against the
same search without the four switches. Turning off the history malus, or the malus and IIR, reaches
depth 9 sooner but scored 7/16 against the default, so every switch stays on by default; the Lab
says that faster to a depth is not always stronger.

## 4. Look and speed of the app

- Drawer panels and screens that are not needed to show the board (position editor, several boards,
  split-screen board, rivals, study cards, challenges) load on first use: main bundle 844 → 810 kB.
- Text selection, focus rings, primary hover and card hover refined; Lab palette moved to neutral
  graphite with clearer tabs, folders and active states.

## Not verified

- The 3D view's frame rate on a weak GPU (checked on this machine only).
- "Maximum speed" thread count: it picks min(cores − 1, 8); Auto-tune measures the real best.

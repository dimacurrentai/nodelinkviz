//! Layered orthogonal layout for node-link diagrams.
//!
//! This is a Rust library. [`layout`] places the cards and routes the wires.
//! The `wasm` feature compiles that same function to WebAssembly as
//! `layoutJson`, so a browser does not carry a second copy of the algorithm.
//!
//! Cards are rounded rectangles. Wires run on horizontal and vertical lines
//! joined by quarter-circle arcs. The steps are the published ones: break
//! cycles, assign a lane by the longest incoming path, reorder a lane with the
//! barycenter heuristic, then route each wire. Wires that share a side of a
//! card leave at different points. One arrow sits on the midline. Several stay
//! evenly spaced around that line, no farther apart than the gutter gap. A
//! card then shifts up or down, short of its neighbors, when that makes a wire
//! into the next lane horizontal. Each card keeps its own size. A lane that
//! sends arrows onward is flush on the right, and the last lane is flush on
//! the left, so those arrows leave and arrive on vertical lines. Close bends
//! nest around one center. A wider gap shares one spine in the gutter, clear
//! of the rounded corner. [`Direction`] turns the lanes into rows.
//!
//! The code is original to this crate.

#![forbid(unsafe_code)]

mod arrange;
mod route;

#[cfg(feature = "wasm")]
mod wasm;

use serde::Deserialize;
use serde::Serialize;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fmt;

/// A card to place. `width` and `height` are in the same units as the gaps.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Node {
    pub id: String,
    pub width: f64,
    pub height: f64,
}

/// A directed wire. A wire whose ends are the same node is drawn as a loop.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Edge {
    pub id: String,
    pub source: String,
    pub target: String,
}

/// Distances the layout keeps. Gaps are in the same units as node sizes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// Space between cards stacked in one lane.
    pub node_gap: f64,
    /// Space between the right of one lane and the left of the next.
    pub lane_gap: f64,
    /// Space between parallel vertical runs of a wire.
    pub edge_gap: f64,
    /// Corner radius of a card, clamped to half its shorter side.
    pub node_radius: f64,
    /// Radius of an ordinary wire bend. A shared joint uses this as its inner arc.
    pub bend_radius: f64,
    /// How many barycenter passes to try. Each pass keeps the order only when
    /// it cuts the number of crossings.
    pub sweeps: u32,
    /// Which way the lanes run. With `TB` the lanes are rows: `lane_gap` is the
    /// space between rows and `node_gap` the space between cards in a row.
    pub direction: Direction,
    /// On a chart of at most 40 cards, also try other orders of the cards in
    /// each lane, and other gaps for the wires that pass through a lane, and
    /// keep the drawing with the fewest crossings. Off keeps the barycenter
    /// order.
    pub search: bool,
}

/// Which way the arrows flow, as Graphviz `rankdir` names it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    /// Left to right: lanes are columns.
    #[default]
    #[serde(rename = "LR")]
    LeftRight,
    /// Top to bottom: lanes are rows. `UD` is accepted as well.
    #[serde(rename = "TB", alias = "UD")]
    TopBottom,
    /// Right to left.
    #[serde(rename = "RL")]
    RightLeft,
    /// Bottom to top.
    #[serde(rename = "BT", alias = "DU")]
    BottomTop,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            node_gap: 36.0,
            lane_gap: 60.0,
            edge_gap: 14.0,
            node_radius: 10.0,
            bend_radius: 14.0,
            sweeps: 4,
            direction: Direction::LeftRight,
            search: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlacedNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Corner radius of the rounded rectangle. Never more than half the shorter side.
    pub radius: f64,
}

/// One step of a wire. The first segment is the start of the path.
///
/// A line runs straight to `(x, y)` and is horizontal or vertical. An arc is a
/// quarter circle from the previous point to `(x, y)` around `(cx, cy)`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Segment {
    Line {
        x: f64,
        y: f64,
    },
    Arc {
        x: f64,
        y: f64,
        cx: f64,
        cy: f64,
        radius: f64,
        clockwise: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlacedEdge {
    pub id: String,
    pub segments: Vec<Segment>,
}

/// Cards and wires after layout. The origin is the top-left of the bounding box.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Layout {
    pub width: f64,
    pub height: f64,
    pub nodes: Vec<PlacedNode>,
    pub edges: Vec<PlacedEdge>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    EmptyId,
    DuplicateNode(String),
    DuplicateEdge(String),
    UnknownEndpoint { edge: String, node: String },
    InvalidSize { node: String },
    InvalidOption(&'static str),
    Spec(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::EmptyId => write!(f, "a node or edge id is empty"),
            Error::DuplicateNode(id) => write!(f, "duplicate node id {id}"),
            Error::DuplicateEdge(id) => write!(f, "duplicate edge id {id}"),
            Error::UnknownEndpoint { edge, node } => {
                write!(f, "edge {edge} names unknown node {node}")
            }
            Error::InvalidSize { node } => {
                write!(
                    f,
                    "node {node} needs a finite, non-negative width and height"
                )
            }
            Error::InvalidOption(name) => {
                write!(f, "{name} needs a finite, non-negative number")
            }
            Error::Spec(message) => write!(f, "the layout spec is not valid JSON: {message}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    #[serde(default)]
    options: Options,
}

/// Place `nodes` and route `edges`.
pub fn layout(nodes: &[Node], edges: &[Edge], options: &Options) -> Result<Layout, Error> {
    check_options(options)?;
    let ends = check_graph(nodes, edges)?;
    if nodes.is_empty() {
        return Ok(Layout {
            width: 0.0,
            height: 0.0,
            nodes: Vec::new(),
            edges: Vec::new(),
        });
    }
    // Two placements of the barycenter order: lanes stacked on their middles,
    // and each card moved onto the middle card it points at, which fans a tree
    // out from its root. A small chart then tries other orders of each lane
    // and other gaps for the wires that pass through a lane. The drawing whose
    // wires cross less wins, then the one with less wire. A tie keeps the
    // plan tried first, so the stacked barycenter lanes win when nothing beats
    // them.
    // A column layout is drawn once. Rows are that layout turned on its side:
    // each card's width and height swap going in, and x and y swap coming out.
    let sideways = matches!(
        options.direction,
        Direction::TopBottom | Direction::BottomTop
    );
    let turned: Vec<Node>;
    let nodes = if sideways {
        turned = nodes
            .iter()
            .map(|node| Node {
                id: node.id.clone(),
                width: node.height,
                height: node.width,
            })
            .collect();
        &turned[..]
    } else {
        nodes
    };
    let graph = arrange::build(nodes, &ends, options);
    let order: Vec<Vec<usize>> = arrange::barycenter(&graph, options.sweeps)
        .into_iter()
        .map(|lane| {
            lane.into_iter()
                .filter(|&vertex| !graph.is_spacer(vertex))
                .collect()
        })
        .collect();
    let mut search = Search::new(nodes, edges, &graph, options);
    let free = vec![None; graph.vertices.len()];
    for balanced in [false, true] {
        search.try_plan(Plan {
            lanes: order.clone(),
            gaps: free.clone(),
            balanced,
        });
    }
    search.explore();
    let mut laid = search.into_best();
    match options.direction {
        Direction::LeftRight => {}
        Direction::TopBottom => transpose(&mut laid),
        Direction::RightLeft => mirror_x(&mut laid),
        Direction::BottomTop => {
            transpose(&mut laid);
            mirror_y(&mut laid);
        }
    }
    shift_to_origin(&mut laid);
    Ok(laid)
}

/// One way to arrange the lanes: each lane's cards from the top, the gap each
/// spacer takes (`None` for the gap nearest its target), and whether cards
/// move onto the middle card they point at.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Plan {
    lanes: Vec<Vec<usize>>,
    gaps: Vec<Option<usize>>,
    balanced: bool,
}

/// How good a drawing is, compared in this order: wires through cards, then
/// crossings, then bends, then wire length. Less is better.
struct Score {
    through_cards: usize,
    crossings: usize,
    bends: usize,
    length: f64,
}

impl Score {
    fn of(laid: &Layout) -> Self {
        Score {
            through_cards: through_cards(laid),
            crossings: crossings(laid),
            bends: laid
                .edges
                .iter()
                .flat_map(|edge| &edge.segments)
                .filter(|segment| matches!(segment, Segment::Arc { .. }))
                .count(),
            length: wire_length(laid),
        }
    }

    fn beats(&self, other: &Score) -> bool {
        let counts = (self.through_cards, self.crossings, self.bends);
        let others = (other.through_cards, other.crossings, other.bends);
        counts < others || (counts == others && self.length < other.length - 1e-6)
    }
}

/// How many wire pieces run through a card. A straight piece is tested whole.
/// A quarter circle is tested at points along it.
fn through_cards(laid: &Layout) -> usize {
    let inset = 0.01;
    let inside = |x: f64, y: f64| {
        laid.nodes.iter().any(|card| {
            x > card.x + inset
                && x < card.x + card.width - inset
                && y > card.y + inset
                && y < card.y + card.height - inset
        })
    };
    let mut count = 0;
    for edge in &laid.edges {
        for pair in edge.segments.windows(2) {
            let (ax, ay) = segment_end(&pair[0]);
            let hits = match pair[1] {
                Segment::Line { x: bx, y: by } => laid.nodes.iter().any(|card| {
                    ax.max(bx) > card.x + inset
                        && ax.min(bx) < card.x + card.width - inset
                        && ay.max(by) > card.y + inset
                        && ay.min(by) < card.y + card.height - inset
                }),
                Segment::Arc {
                    x,
                    y,
                    cx,
                    cy,
                    radius,
                    clockwise,
                } => {
                    let from = (ay - cy).atan2(ax - cx);
                    let mut sweep = (y - cy).atan2(x - cx) - from;
                    if clockwise && sweep < 0.0 {
                        sweep += std::f64::consts::TAU;
                    } else if !clockwise && sweep > 0.0 {
                        sweep -= std::f64::consts::TAU;
                    }
                    (0..=8).any(|step| {
                        let angle = from + sweep * step as f64 / 8.0;
                        inside(cx + radius * angle.cos(), cy + radius * angle.sin())
                    })
                }
            };
            if hits {
                count += 1;
            }
        }
    }
    count
}

/// The best drawing among the plans tried, by [`Score`]. The first plan tried
/// wins a tie.
struct Search<'a> {
    nodes: &'a [Node],
    edges: &'a [Edge],
    graph: &'a arrange::Graph,
    options: &'a Options,
    tried: HashSet<Plan>,
    budget: usize,
    best: Option<(Score, Layout, Plan)>,
}

/// A chart with more cards than this keeps the two barycenter plans.
const SEARCH_CARDS: usize = 40;

/// Laying out and routing one plan costs about the square of the number of
/// cards, spacers, and links. The search may spend this much in all, and
/// tries at most `SEARCH_PLANS` plans.
const SEARCH_WORK: usize = 2_500_000;
const SEARCH_PLANS: usize = 500;

impl<'a> Search<'a> {
    fn new(
        nodes: &'a [Node],
        edges: &'a [Edge],
        graph: &'a arrange::Graph,
        options: &'a Options,
    ) -> Self {
        let size = graph.vertices.len() + graph.links.len() + edges.len() + 1;
        Search {
            nodes,
            edges,
            graph,
            options,
            tried: HashSet::new(),
            budget: (SEARCH_WORK / (size * size)).min(SEARCH_PLANS),
            best: None,
        }
    }

    /// Lay out `plan` and keep it if it beats the best so far. Returns whether
    /// it did.
    fn try_plan(&mut self, plan: Plan) -> bool {
        if self.tried.contains(&plan) {
            return false;
        }
        self.tried.insert(plan.clone());
        self.budget = self.budget.saturating_sub(1);
        let (laid, seated) =
            place_and_route(self.nodes, self.edges, self.graph, &plan, self.options);
        let score = Score::of(&laid);
        let better = self
            .best
            .as_ref()
            .is_none_or(|(kept, _, _)| score.beats(kept));
        if better {
            // Later plans start from the gaps the spacers really took.
            let plan = Plan {
                gaps: seated,
                ..plan
            };
            self.best = Some((score, laid, plan));
        }
        better
    }

    /// On a small chart, try other orders of the cards in each lane and other
    /// gaps for the spacers: every combination when there are few enough,
    /// otherwise single swaps and moves from the best plan until none helps.
    fn explore(&mut self) {
        if !self.options.search || self.graph.real.len() > SEARCH_CARDS || self.best.is_none() {
            return;
        }
        let start = self.best.as_ref().expect("a plan").2.clone();
        let spacers: Vec<Vec<usize>> = (0..self.graph.layer_count())
            .map(|layer| {
                (0..self.graph.vertices.len())
                    .filter(|&vertex| {
                        self.graph.is_spacer(vertex) && self.graph.vertices[vertex].layer == layer
                    })
                    .collect()
            })
            .collect();
        let mut combinations = 2usize;
        for (lane, members) in start.lanes.iter().enumerate() {
            let cards = members.len();
            let orders = (1..=cards).fold(1usize, |product, k| product.saturating_mul(k));
            let seats = (cards + 1).saturating_pow(spacers[lane].len() as u32);
            combinations = combinations.saturating_mul(orders.saturating_mul(seats));
        }
        if combinations <= self.budget {
            self.every_plan(&start, &spacers);
        } else {
            self.climb(start, &spacers);
        }
    }

    fn every_plan(&mut self, start: &Plan, spacers: &[Vec<usize>]) {
        // Each lane's choices: an order of its cards, and a gap per spacer.
        let choices: Vec<Vec<(Vec<usize>, Vec<usize>)>> = start
            .lanes
            .iter()
            .enumerate()
            .map(|(lane, members)| {
                let mut found = Vec::new();
                for cards in permutations(members) {
                    for seats in seatings(spacers[lane].len(), members.len() + 1) {
                        found.push((cards.clone(), seats));
                    }
                }
                found
            })
            .collect();
        let mut pick = vec![0usize; choices.len()];
        loop {
            let mut plan = start.clone();
            for (lane, &chosen) in pick.iter().enumerate() {
                let (cards, seats) = &choices[lane][chosen];
                plan.lanes[lane] = cards.clone();
                for (&spacer, &seat) in spacers[lane].iter().zip(seats) {
                    plan.gaps[spacer] = Some(seat);
                }
            }
            for balanced in [false, true] {
                self.try_plan(Plan {
                    balanced,
                    ..plan.clone()
                });
            }
            let mut lane = 0;
            while lane < pick.len() {
                pick[lane] += 1;
                if pick[lane] < choices[lane].len() {
                    break;
                }
                pick[lane] = 0;
                lane += 1;
            }
            if lane == pick.len() {
                return;
            }
        }
    }

    fn climb(&mut self, start: Plan, spacers: &[Vec<usize>]) {
        let mut current = start;
        loop {
            let mut moves = vec![Plan {
                balanced: !current.balanced,
                ..current.clone()
            }];
            for (lane, members) in current.lanes.iter().enumerate() {
                for at in 1..members.len() {
                    let mut plan = current.clone();
                    plan.lanes[lane].swap(at - 1, at);
                    moves.push(plan);
                }
                for &spacer in &spacers[lane] {
                    for seat in 0..=members.len() {
                        if current.gaps[spacer] != Some(seat) {
                            let mut plan = current.clone();
                            plan.gaps[spacer] = Some(seat);
                            moves.push(plan);
                        }
                    }
                }
            }
            let mut improved = false;
            for plan in moves {
                if self.budget == 0 {
                    return;
                }
                if self.try_plan(plan) {
                    current = self.best.as_ref().expect("a plan").2.clone();
                    improved = true;
                    break;
                }
            }
            if !improved {
                return;
            }
        }
    }

    fn into_best(self) -> Layout {
        self.best.expect("at least one plan").1
    }
}

fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut found = Vec::new();
    for (at, &first) in items.iter().enumerate() {
        let mut rest = items.to_vec();
        rest.remove(at);
        for mut tail in permutations(&rest) {
            tail.insert(0, first);
            found.push(tail);
        }
    }
    found
}

/// Every way to give `count` spacers one of `gaps` gaps each.
fn seatings(count: usize, gaps: usize) -> Vec<Vec<usize>> {
    let mut found = vec![Vec::new()];
    for _ in 0..count {
        found = found
            .into_iter()
            .flat_map(|seats: Vec<usize>| {
                (0..gaps).map(move |gap| {
                    let mut next = seats.clone();
                    next.push(gap);
                    next
                })
            })
            .collect();
    }
    found
}

fn place_and_route(
    nodes: &[Node],
    edges: &[Edge],
    graph: &arrange::Graph,
    plan: &Plan,
    options: &Options,
) -> (Layout, Vec<Option<usize>>) {
    let mut drawing = arrange::arrange(graph, &plan.lanes, &plan.gaps, options, plan.balanced);
    let polylines = route::route(&mut drawing, options);
    // The gap each spacer ended in: how many cards of its lane sit above it.
    let seated = drawing
        .vertices
        .iter()
        .map(|vertex| {
            vertex.node.is_none().then(|| {
                drawing
                    .vertices
                    .iter()
                    .filter(|card| {
                        card.node.is_some() && card.layer == vertex.layer && card.y < vertex.y
                    })
                    .count()
            })
        })
        .collect();
    let laid = Layout {
        width: 0.0,
        height: 0.0,
        nodes: drawing
            .real
            .iter()
            .map(|&vertex| {
                let placed = &drawing.vertices[vertex];
                PlacedNode {
                    id: nodes[placed.node.expect("real vertex")].id.clone(),
                    x: placed.x,
                    y: placed.y,
                    width: placed.w,
                    height: placed.h,
                    radius: placed.radius,
                }
            })
            .collect(),
        edges: edges
            .iter()
            .enumerate()
            .map(|(index, edge)| PlacedEdge {
                id: edge.id.clone(),
                segments: polylines[index].clone(),
            })
            .collect(),
    };
    (laid, seated)
}

/// How many times the wires cross.
///
/// Two straight pieces that cut each other count once. A wire that passes
/// through another wire's bend counts too: the bend's end lies on the passing
/// piece, and the bending wire comes from one side of it and leaves on the
/// other. A wire that only runs along another, as on a shared spine, does not.
fn crossings(laid: &Layout) -> usize {
    let wires: Vec<Vec<(f64, f64)>> = laid
        .edges
        .iter()
        .map(|edge| edge.segments.iter().map(segment_end).collect())
        .collect();
    // (wire, index of the piece's first point)
    let pieces: Vec<(usize, usize)> = wires
        .iter()
        .enumerate()
        .flat_map(|(wire, points)| (0..points.len().saturating_sub(1)).map(move |at| (wire, at)))
        .collect();
    let ends = |&(wire, at): &(usize, usize)| (wires[wire][at], wires[wire][at + 1]);
    let boxes: Vec<(f64, f64, f64, f64)> = pieces
        .iter()
        .map(|piece| {
            let (a, b) = ends(piece);
            (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1))
        })
        .collect();
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|&left, &right| boxes[left].0.partial_cmp(&boxes[right].0).unwrap());
    // The bend at the end of `piece` crosses `other` when that point lies
    // inside `other` and the wire's points on either side of the bend sit on
    // opposite sides of it.
    let bends_across = |piece: &(usize, usize), other: &(usize, usize)| {
        let (wire, at) = *piece;
        if at + 2 >= wires[wire].len() {
            return false;
        }
        let (c, d) = ends(other);
        let bend = wires[wire][at + 1];
        if !inside(bend, c, d) {
            return false;
        }
        turn(c, d, wires[wire][at]) * turn(c, d, wires[wire][at + 2]) < -1e-6
    };
    let mut count = 0;
    for (place, &left) in order.iter().enumerate() {
        for &right in &order[place + 1..] {
            if boxes[right].0 > boxes[left].1 {
                break;
            }
            if pieces[left].0 == pieces[right].0
                || boxes[right].2 > boxes[left].3
                || boxes[left].2 > boxes[right].3
            {
                continue;
            }
            let (a, b) = ends(&pieces[left]);
            let (c, d) = ends(&pieces[right]);
            if proper_cross(a, b, c, d)
                || bends_across(&pieces[left], &pieces[right])
                || bends_across(&pieces[right], &pieces[left])
            {
                count += 1;
            }
        }
    }
    count
}

fn turn(p: (f64, f64), q: (f64, f64), r: (f64, f64)) -> f64 {
    (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
}

/// Whether `p` lies on the piece from `a` to `b`, short of both of its ends.
fn inside(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> bool {
    let length = (b.0 - a.0).hypot(b.1 - a.1);
    if length < 1e-9 || turn(a, b, p).abs() > 1e-6 * length.max(1.0) {
        return false;
    }
    let along = ((p.0 - a.0) * (b.0 - a.0) + (p.1 - a.1) * (b.1 - a.1)) / length;
    along > 1e-6 && along < length - 1e-6
}

/// Total length of the wires, each arc counted as its chord.
fn wire_length(laid: &Layout) -> f64 {
    laid.edges
        .iter()
        .flat_map(|edge| edge.segments.windows(2))
        .map(|pair| {
            let (ax, ay) = segment_end(&pair[0]);
            let (bx, by) = segment_end(&pair[1]);
            (bx - ax).hypot(by - ay)
        })
        .sum()
}

fn proper_cross(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let tiny = 1e-6;
    turn(c, d, a) * turn(c, d, b) < -tiny && turn(a, b, c) * turn(a, b, d) < -tiny
}

/// Lay out a JSON spec and return the JSON layout.
///
/// Nodes and edges use `id`, `width`, `height`, `source`, and `target`.
/// Options use `nodeGap`, `laneGap`, `edgeGap`, `nodeRadius`, `bendRadius`,
/// `sweeps`, `direction` (`"LR"`, `"TB"`, `"RL"`, or `"BT"`), and `search`.
/// Missing options keep their defaults. The `wasm` feature exports
/// this function to the browser.
pub fn layout_json(spec: &str) -> Result<String, Error> {
    let spec: Spec = serde_json::from_str(spec).map_err(|err| Error::Spec(err.to_string()))?;
    let laid = layout(&spec.nodes, &spec.edges, &spec.options)?;
    serde_json::to_string(&laid).map_err(|err| Error::Spec(err.to_string()))
}

fn check_options(options: &Options) -> Result<(), Error> {
    for (name, value) in [
        ("nodeGap", options.node_gap),
        ("laneGap", options.lane_gap),
        ("edgeGap", options.edge_gap),
        ("nodeRadius", options.node_radius),
        ("bendRadius", options.bend_radius),
    ] {
        if !value.is_finite() || value < 0.0 {
            return Err(Error::InvalidOption(name));
        }
    }
    Ok(())
}

fn check_graph(nodes: &[Node], edges: &[Edge]) -> Result<Vec<(usize, usize)>, Error> {
    let mut index = HashMap::with_capacity(nodes.len());
    for (i, node) in nodes.iter().enumerate() {
        if node.id.is_empty() {
            return Err(Error::EmptyId);
        }
        if index.insert(node.id.as_str(), i).is_some() {
            return Err(Error::DuplicateNode(node.id.clone()));
        }
        if !node.width.is_finite()
            || !node.height.is_finite()
            || node.width < 0.0
            || node.height < 0.0
        {
            return Err(Error::InvalidSize {
                node: node.id.clone(),
            });
        }
    }
    let mut seen_edges = HashMap::with_capacity(edges.len());
    let mut ends = Vec::with_capacity(edges.len());
    for edge in edges {
        if edge.id.is_empty() {
            return Err(Error::EmptyId);
        }
        if seen_edges.insert(edge.id.as_str(), ()).is_some() {
            return Err(Error::DuplicateEdge(edge.id.clone()));
        }
        let source = lookup(&index, edge, &edge.source)?;
        let target = lookup(&index, edge, &edge.target)?;
        ends.push((source, target));
    }
    Ok(ends)
}

fn lookup(index: &HashMap<&str, usize>, edge: &Edge, node: &str) -> Result<usize, Error> {
    index
        .get(node)
        .copied()
        .ok_or_else(|| Error::UnknownEndpoint {
            edge: edge.id.clone(),
            node: node.to_string(),
        })
}

fn shift_to_origin(laid: &mut Layout) {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for node in &laid.nodes {
        min_x = min_x.min(node.x);
        min_y = min_y.min(node.y);
        max_x = max_x.max(node.x + node.width);
        max_y = max_y.max(node.y + node.height);
    }
    for edge in &laid.edges {
        for segment in &edge.segments {
            let (x, y) = segment_end(segment);
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if !min_x.is_finite() {
        return;
    }
    for node in &mut laid.nodes {
        node.x -= min_x;
        node.y -= min_y;
    }
    for edge in &mut laid.edges {
        for segment in &mut edge.segments {
            match segment {
                Segment::Line { x, y } => {
                    *x -= min_x;
                    *y -= min_y;
                }
                Segment::Arc { x, y, cx, cy, .. } => {
                    *x -= min_x;
                    *y -= min_y;
                    *cx -= min_x;
                    *cy -= min_y;
                }
            }
        }
    }
    laid.width = max_x - min_x;
    laid.height = max_y - min_y;
}

/// Swap x and y. A reflection, so every arc turns the other way.
fn transpose(laid: &mut Layout) {
    for node in &mut laid.nodes {
        std::mem::swap(&mut node.x, &mut node.y);
        std::mem::swap(&mut node.width, &mut node.height);
    }
    for edge in &mut laid.edges {
        for segment in &mut edge.segments {
            match segment {
                Segment::Line { x, y } => std::mem::swap(x, y),
                Segment::Arc {
                    x,
                    y,
                    cx,
                    cy,
                    clockwise,
                    ..
                } => {
                    std::mem::swap(x, y);
                    std::mem::swap(cx, cy);
                    *clockwise = !*clockwise;
                }
            }
        }
    }
}

/// Flip left and right. The origin is fixed again by [`shift_to_origin`].
fn mirror_x(laid: &mut Layout) {
    transpose(laid);
    mirror_y(laid);
    transpose(laid);
}

/// Flip top and bottom. The origin is fixed again by [`shift_to_origin`].
fn mirror_y(laid: &mut Layout) {
    for node in &mut laid.nodes {
        node.y = -(node.y + node.height);
    }
    for edge in &mut laid.edges {
        for segment in &mut edge.segments {
            match segment {
                Segment::Line { y, .. } => *y = -*y,
                Segment::Arc {
                    y, cy, clockwise, ..
                } => {
                    *y = -*y;
                    *cy = -*cy;
                    *clockwise = !*clockwise;
                }
            }
        }
    }
}

fn segment_end(segment: &Segment) -> (f64, f64) {
    match segment {
        Segment::Line { x, y } | Segment::Arc { x, y, .. } => (*x, *y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_json_spec() {
        let raw = r#"{
            "nodes": [
                {"id": "a", "width": 80, "height": 40},
                {"id": "b", "width": 80, "height": 40}
            ],
            "edges": [{"id": "e", "source": "a", "target": "b"}],
            "options": {"laneGap": 60, "nodeGap": 36}
        }"#;
        let text = layout_json(raw).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let ax = value["nodes"][0]["x"].as_f64().unwrap();
        let bx = value["nodes"][1]["x"].as_f64().unwrap();
        assert!(bx > ax);
        let segments = value["edges"][0]["segments"].as_array().unwrap();
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0]["kind"], "line");
        assert_eq!(segments[1]["kind"], "line");
        assert!(value["nodes"][0]["radius"].as_f64().unwrap() > 0.0);
    }

    #[test]
    fn rejects_broken_json() {
        let err = layout_json("{").unwrap_err();
        assert!(err.to_string().contains("not valid JSON"));
    }

    #[test]
    fn repeats_json_for_the_same_spec() {
        let raw = r#"{"nodes":[{"id":"a","width":30,"height":20},{"id":"b","width":40,"height":24},{"id":"c","width":28,"height":36}],"edges":[{"id":"ab","source":"a","target":"b"},{"id":"ac","source":"a","target":"c"},{"id":"cb","source":"c","target":"b"}]}"#;
        assert_eq!(layout_json(raw).unwrap(), layout_json(raw).unwrap());
    }
}

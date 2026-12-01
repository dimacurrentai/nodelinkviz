//! Cycle breaking, lane assignment, barycenter order, and card coordinates.
//!
//! A wire that skips one or more lanes gets a zero-size spacer in each lane it
//! crosses. The spacer is not a row: after the cards are stacked, it sits in
//! the gap closest to its target so the wire does not cut through a card.

use crate::Node;
use crate::Options;
use std::collections::VecDeque;

const EPS: f64 = 1e-6;

#[derive(Clone)]
pub struct Vertex {
    pub node: Option<usize>,
    pub layer: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Corner radius of a real card. Spacers are zero.
    pub radius: f64,
    /// For a spacer, the gap it must sit in: the number of cards in its lane
    /// above it. `None` lets it take the gap nearest its target.
    pub gap: Option<usize>,
}

#[derive(Clone)]
pub struct Link {
    pub edge: usize,
    pub from: usize,
    pub to: usize,
}

pub struct Drawing {
    pub vertices: Vec<Vertex>,
    /// Real vertices, in the caller's node order.
    pub real: Vec<usize>,
    pub links: Vec<Link>,
    pub backward: Vec<usize>,
    pub same_layer: Vec<usize>,
    pub loops: Vec<usize>,
    pub ends: Vec<(usize, usize)>,
    pub lane_left: Vec<f64>,
    pub lane_right: Vec<f64>,
}

/// The cards, the spacers, and the links between them, before any order or
/// coordinates.
#[derive(Clone)]
pub struct Graph {
    pub vertices: Vec<Vertex>,
    pub real: Vec<usize>,
    pub links: Vec<Link>,
    pub backward: Vec<usize>,
    pub same_layer: Vec<usize>,
    pub loops: Vec<usize>,
    pub ends: Vec<(usize, usize)>,
}

impl Graph {
    pub fn layer_count(&self) -> usize {
        self.vertices
            .iter()
            .map(|vertex| vertex.layer + 1)
            .max()
            .unwrap_or(0)
    }

    pub fn is_spacer(&self, vertex: usize) -> bool {
        self.vertices[vertex].node.is_none()
    }
}

pub fn build(nodes: &[Node], ends: &[(usize, usize)], options: &Options) -> Graph {
    let reversed = feedback_arcs(nodes.len(), ends);
    let forward: Vec<(usize, usize, usize)> = ends
        .iter()
        .enumerate()
        .filter(|(edge, (source, target))| source != target && !reversed[*edge])
        .map(|(edge, (source, target))| (edge, *source, *target))
        .collect();
    let layer_of = lanes(nodes.len(), &forward);

    let mut vertices = Vec::new();
    let mut real = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        real.push(vertices.len());
        vertices.push(Vertex {
            node: Some(index),
            layer: layer_of[index],
            x: 0.0,
            y: 0.0,
            w: node.width,
            h: node.height,
            radius: card_radius(node.width, node.height, options.node_radius),
            gap: None,
        });
    }

    let mut links = Vec::new();
    let mut backward = Vec::new();
    let mut same_layer = Vec::new();
    let mut loops = Vec::new();
    for (edge, &(source, target)) in ends.iter().enumerate() {
        if source == target {
            loops.push(edge);
            continue;
        }
        if layer_of[source] < layer_of[target] {
            let mut previous = real[source];
            for layer in layer_of[source] + 1..layer_of[target] {
                let spacer = vertices.len();
                vertices.push(Vertex {
                    node: None,
                    layer,
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                    radius: 0.0,
                    gap: None,
                });
                links.push(Link {
                    edge,
                    from: previous,
                    to: spacer,
                });
                previous = spacer;
            }
            links.push(Link {
                edge,
                from: previous,
                to: real[target],
            });
        } else if layer_of[source] > layer_of[target] {
            backward.push(edge);
        } else {
            same_layer.push(edge);
        }
    }

    Graph {
        vertices,
        real,
        links,
        backward,
        same_layer,
        loops,
        ends: ends.to_vec(),
    }
}

/// Each lane's cards and spacers, ordered by barycenter sweeps.
pub fn barycenter(graph: &Graph, sweeps: u32) -> Vec<Vec<usize>> {
    let mut order = initial_order(&graph.vertices);
    sweep(&mut order, &graph.links, sweeps);
    order
}

/// Coordinates for every card and spacer. `order` gives each lane's cards from
/// the top. A spacer sits in the gap its `gap` names, or else in the gap
/// nearest its target.
pub fn arrange(
    graph: &Graph,
    order: &[Vec<usize>],
    gaps: &[Option<usize>],
    options: &Options,
    balanced: bool,
) -> Drawing {
    let mut vertices = graph.vertices.clone();
    for (vertex, gap) in vertices.iter_mut().zip(gaps) {
        vertex.gap = *gap;
    }
    // Every spacer belongs to its lane too, whether or not `order` lists it.
    let mut lanes: Vec<Vec<usize>> = order
        .iter()
        .map(|lane| {
            lane.iter()
                .copied()
                .filter(|&vertex| !graph.is_spacer(vertex))
                .collect()
        })
        .collect();
    lanes.resize(graph.layer_count(), Vec::new());
    for (index, vertex) in vertices.iter().enumerate() {
        if vertex.node.is_none() {
            lanes[vertex.layer].push(index);
        }
    }
    let (lane_left, lane_right) = place(&mut vertices, &lanes, &graph.links, options, balanced);
    Drawing {
        vertices,
        real: graph.real.clone(),
        links: graph.links.clone(),
        backward: graph.backward.clone(),
        same_layer: graph.same_layer.clone(),
        loops: graph.loops.clone(),
        ends: graph.ends.clone(),
        lane_left,
        lane_right,
    }
}

/// Depth-first search. An edge into a node already on the stack closes a cycle,
/// so it is left out of the lane assignment.
fn feedback_arcs(node_count: usize, ends: &[(usize, usize)]) -> Vec<bool> {
    let mut outgoing: Vec<Vec<(usize, usize)>> = vec![Vec::new(); node_count];
    for (edge, &(source, target)) in ends.iter().enumerate() {
        if source != target {
            outgoing[source].push((target, edge));
        }
    }
    let mut color = vec![0u8; node_count];
    let mut reversed = vec![false; ends.len()];
    for start in 0..node_count {
        if color[start] == 0 {
            mark(start, &outgoing, &mut color, &mut reversed);
        }
    }
    reversed
}

fn mark(start: usize, outgoing: &[Vec<(usize, usize)>], color: &mut [u8], reversed: &mut [bool]) {
    let mut stack = vec![(start, 0usize)];
    color[start] = 1;
    while let Some((node, next)) = stack.pop() {
        if next == outgoing[node].len() {
            color[node] = 2;
            continue;
        }
        stack.push((node, next + 1));
        let (target, edge) = outgoing[node][next];
        match color[target] {
            1 => reversed[edge] = true,
            0 => {
                color[target] = 1;
                stack.push((target, 0));
            }
            _ => {}
        }
    }
}

fn lanes(node_count: usize, forward: &[(usize, usize, usize)]) -> Vec<usize> {
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut pending = vec![0usize; node_count];
    for &(_, source, target) in forward {
        outgoing[source].push(target);
        pending[target] += 1;
    }
    let mut queue: VecDeque<usize> = (0..node_count).filter(|&node| pending[node] == 0).collect();
    let mut layer = vec![0usize; node_count];
    while let Some(node) = queue.pop_front() {
        for &target in &outgoing[node] {
            layer[target] = layer[target].max(layer[node] + 1);
            pending[target] -= 1;
            if pending[target] == 0 {
                queue.push_back(target);
            }
        }
    }
    layer
}

fn initial_order(vertices: &[Vertex]) -> Vec<Vec<usize>> {
    let layers = vertices
        .iter()
        .map(|vertex| vertex.layer)
        .max()
        .map(|layer| layer + 1)
        .unwrap_or(0);
    let mut order = vec![Vec::new(); layers];
    let mut reals: Vec<usize> = (0..vertices.len())
        .filter(|&index| vertices[index].node.is_some())
        .collect();
    reals.sort_by_key(|&index| vertices[index].node.unwrap());
    for index in reals {
        order[vertices[index].layer].push(index);
    }
    for (index, vertex) in vertices.iter().enumerate() {
        if vertex.node.is_none() {
            order[vertex.layer].push(index);
        }
    }
    order
}

fn sweep(order: &mut [Vec<usize>], links: &[Link], sweeps: u32) {
    if order.len() < 2 || sweeps == 0 {
        return;
    }
    let mut best = order.to_vec();
    let mut best_crossings = crossings(&best, links);
    let mut current = best.clone();
    for pass in 0..sweeps {
        if pass % 2 == 0 {
            for layer in 1..current.len() {
                reorder(&mut current, layer, links, true);
            }
        } else {
            for layer in (0..current.len() - 1).rev() {
                reorder(&mut current, layer, links, false);
            }
        }
        let found = crossings(&current, links);
        if found < best_crossings {
            best_crossings = found;
            best = current.clone();
        }
    }
    order.clone_from_slice(&best);
}

fn reorder(order: &mut [Vec<usize>], layer: usize, links: &[Link], toward_previous: bool) {
    let other = if toward_previous {
        layer - 1
    } else {
        layer + 1
    };
    let mut rank = vec![0.0f64; rank_len(order)];
    for (place, &vertex) in order[other].iter().enumerate() {
        rank[vertex] = place as f64;
    }
    let here = &order[layer];
    let mut keyed: Vec<(usize, f64, usize)> = here
        .iter()
        .enumerate()
        .map(|(place, &vertex)| {
            let neighbors = neighbor_ranks(vertex, links, &rank, toward_previous);
            let key = if neighbors.is_empty() {
                place as f64
            } else {
                neighbors.iter().sum::<f64>() / neighbors.len() as f64
            };
            (vertex, key, place)
        })
        .collect();
    keyed.sort_by(|left, right| {
        left.1
            .partial_cmp(&right.1)
            .unwrap()
            .then(left.2.cmp(&right.2))
    });
    for (place, (vertex, _, _)) in keyed.into_iter().enumerate() {
        order[layer][place] = vertex;
    }
}

fn rank_len(order: &[Vec<usize>]) -> usize {
    order
        .iter()
        .flat_map(|layer| layer.iter().copied())
        .max()
        .map(|index| index + 1)
        .unwrap_or(0)
}

fn neighbor_ranks(vertex: usize, links: &[Link], rank: &[f64], toward_previous: bool) -> Vec<f64> {
    let mut found = Vec::new();
    for link in links {
        let other = if toward_previous && link.to == vertex {
            Some(link.from)
        } else if !toward_previous && link.from == vertex {
            Some(link.to)
        } else {
            None
        };
        if let Some(other) = other {
            found.push(rank[other]);
        }
    }
    found
}

fn crossings(order: &[Vec<usize>], links: &[Link]) -> usize {
    let mut rank = vec![0usize; rank_len(order)];
    let mut layer_of = vec![0usize; rank.len()];
    for (layer, members) in order.iter().enumerate() {
        for (place, &vertex) in members.iter().enumerate() {
            rank[vertex] = place;
            layer_of[vertex] = layer;
        }
    }
    let mut by_layer: Vec<Vec<(usize, usize)>> = vec![Vec::new(); order.len()];
    for link in links {
        by_layer[layer_of[link.from]].push((rank[link.from], rank[link.to]));
    }
    let mut total = 0usize;
    for pairs in &by_layer {
        for (left, right) in pairs.iter().enumerate() {
            for other in &pairs[left + 1..] {
                let sources = right.0 as i32 - other.0 as i32;
                let targets = right.1 as i32 - other.1 as i32;
                if sources.signum() * targets.signum() < 0 {
                    total += 1;
                }
            }
        }
    }
    total
}

pub fn card_radius(width: f64, height: f64, requested: f64) -> f64 {
    let cap = (width.min(height) / 2.0).max(0.0);
    requested.max(0.0).min(cap)
}

fn place(
    vertices: &mut [Vertex],
    order: &[Vec<usize>],
    links: &[Link],
    options: &Options,
    balanced: bool,
) -> (Vec<f64>, Vec<f64>) {
    let mut lane_width = vec![0.0f64; order.len()];
    for (layer, members) in order.iter().enumerate() {
        for &vertex in members {
            if vertices[vertex].node.is_some() {
                lane_width[layer] = lane_width[layer].max(vertices[vertex].w);
            }
        }
    }
    let mut lane_left = vec![0.0; order.len()];
    let mut cursor = 0.0;
    for layer in 0..order.len() {
        lane_left[layer] = cursor;
        cursor += lane_width[layer];
        if layer + 1 != order.len() {
            cursor += options.lane_gap;
        }
    }
    let lane_right: Vec<f64> = lane_left
        .iter()
        .zip(&lane_width)
        .map(|(left, width)| left + width)
        .collect();

    let mut block = Vec::with_capacity(order.len());
    let mut reals = Vec::with_capacity(order.len());
    for members in order {
        let layer_reals: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&vertex| vertices[vertex].node.is_some())
            .collect();
        let mut height = 0.0;
        for (place, &vertex) in layer_reals.iter().enumerate() {
            height += vertices[vertex].h;
            if place + 1 != layer_reals.len() {
                height += options.node_gap;
            }
        }
        block.push(height);
        reals.push(layer_reals);
    }
    let tallest = block.iter().copied().fold(0.0, f64::max);
    let last_layer = order.len().saturating_sub(1);
    for (layer, members) in order.iter().enumerate() {
        for &vertex in members {
            // A lane that sends arrows onward is flush on the right, so those
            // arrows leave on one vertical line. The last lane is flush on the
            // left, so the arrows arrive on one vertical line. A card keeps
            // its own width, and the corner radius stays on the round rect.
            let real = vertices[vertex].node.is_some();
            if real && layer != last_layer {
                vertices[vertex].x = lane_right[layer] - vertices[vertex].w;
            } else {
                vertices[vertex].x = lane_left[layer];
            }
        }
        let mut y = (tallest - block[layer]) / 2.0;
        for (place, &vertex) in reals[layer].iter().enumerate() {
            vertices[vertex].y = y;
            y += vertices[vertex].h;
            if place + 1 != reals[layer].len() {
                y += options.node_gap;
            }
        }
    }
    if balanced {
        balance(vertices, &reals, links, options.node_gap);
    }
    seat_spacers(vertices, &reals, links, options.edge_gap);
    (lane_left, lane_right)
}

/// Move each card with arrows leaving it onto the middle card those arrows
/// reach, last lane first, so a tree fans out from its root. A lane keeps its
/// order and its `node_gap`, so when the wishes collide the cards share the
/// difference.
fn balance(vertices: &mut [Vertex], reals: &[Vec<usize>], links: &[Link], gap: f64) {
    let edge_count = links.iter().map(|link| link.edge + 1).max().unwrap_or(0);
    let mut sources = vec![usize::MAX; edge_count];
    let mut targets = sources.clone();
    for link in links {
        if vertices[link.from].node.is_some() {
            sources[link.edge] = link.from;
        }
        if vertices[link.to].node.is_some() {
            targets[link.edge] = link.to;
        }
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); vertices.len()];
    for (&source, &target) in sources.iter().zip(&targets) {
        if source != usize::MAX && target != usize::MAX {
            children[source].push(target);
        }
    }
    let center = |vertices: &[Vertex], index: usize| vertices[index].y + vertices[index].h / 2.0;
    // The middle card, so one wire can run straight. Of two middle cards, the
    // one nearer the card's current center.
    let median = |vertices: &[Vertex], group: &[usize], now: f64| {
        let mut ys: Vec<f64> = group.iter().map(|&index| center(vertices, index)).collect();
        ys.sort_by(|left, right| left.partial_cmp(right).unwrap());
        let upper = ys[ys.len() / 2];
        if ys.len() % 2 == 1 {
            return upper;
        }
        let lower = ys[ys.len() / 2 - 1];
        if (lower - now).abs() <= (upper - now).abs() {
            lower
        } else {
            upper
        }
    };
    for layer in (0..reals.len()).rev() {
        let wish: Vec<f64> = reals[layer]
            .iter()
            .map(|&index| {
                if children[index].is_empty() {
                    center(vertices, index)
                } else {
                    median(vertices, &children[index], center(vertices, index))
                }
            })
            .collect();
        fit_lane(vertices, &reals[layer], &wish, gap);
    }
}

/// The closest lane, in squared distance, to the wished centers that keeps the
/// lane order and `gap` between neighbors. Pool adjacent violators.
fn fit_lane(vertices: &mut [Vertex], lane: &[usize], wish: &[f64], gap: f64) {
    if lane.is_empty() {
        return;
    }
    let mut offset = Vec::with_capacity(lane.len());
    let mut run = 0.0;
    for &index in lane {
        offset.push(run);
        run += vertices[index].h + gap;
    }
    // Blocks of (sum, count); each block's value is its mean.
    let mut blocks: Vec<(f64, f64, usize)> = Vec::new();
    for (place, &index) in lane.iter().enumerate() {
        let value = wish[place] - vertices[index].h / 2.0 - offset[place];
        blocks.push((value, 1.0, 1));
        while blocks.len() > 1 {
            let last = blocks[blocks.len() - 1];
            let before = blocks[blocks.len() - 2];
            if before.0 / before.1 <= last.0 / last.1 + EPS {
                break;
            }
            blocks.pop();
            let merged = blocks.last_mut().unwrap();
            merged.0 += last.0;
            merged.1 += last.1;
            merged.2 += last.2;
        }
    }
    let mut place = 0;
    for (sum, count, members) in blocks {
        for _ in 0..members {
            vertices[lane[place]].y = sum / count + offset[place];
            place += 1;
        }
    }
}

/// Put each spacer in the gap nearest the card it is heading toward.
pub(crate) fn seat_spacers(
    vertices: &mut [Vertex],
    reals: &[Vec<usize>],
    links: &[Link],
    sep: f64,
) {
    let mut wanted: Vec<Vec<(usize, f64, f64)>> = vec![Vec::new(); reals.len()];
    for (index, vertex) in vertices.iter().enumerate() {
        if vertex.node.is_some() {
            continue;
        }
        let target = walk_center(index, true, links, vertices);
        let source = walk_center(index, false, links, vertices);
        wanted[vertex.layer].push((index, target, source));
    }
    for (layer, group) in wanted.iter_mut().enumerate() {
        group.sort_by(|left, right| {
            left.1
                .partial_cmp(&right.1)
                .unwrap()
                .then(left.0.cmp(&right.0))
        });
        let mut cards: Vec<(f64, f64)> = reals[layer]
            .iter()
            .map(|&vertex| {
                let card = &vertices[vertex];
                (card.y, card.y + card.h)
            })
            .collect();
        cards.sort_by(|left, right| left.0.partial_cmp(&right.0).unwrap());
        let gaps = gap_list(&cards);
        let mut chosen = vec![0usize; group.len()];
        for (place, &(vertex, target, source)) in group.iter().enumerate() {
            chosen[place] = match vertices[vertex].gap {
                Some(gap) => gap.min(gaps.len() - 1),
                None => best_gap(target, source, &gaps),
            };
        }
        for (gap_index, &(lo, hi)) in gaps.iter().enumerate() {
            let mut members = Vec::new();
            for (place, &(vertex, target, _)) in group.iter().enumerate() {
                if chosen[place] == gap_index {
                    members.push((vertex, target));
                }
            }
            if members.is_empty() {
                continue;
            }
            let prefs: Vec<f64> = members.iter().map(|(_, target)| *target).collect();
            let ys = pack_gap(lo, hi, &prefs, sep);
            for (&(vertex, _), y) in members.iter().zip(ys) {
                vertices[vertex].y = y;
            }
        }
    }
}

fn walk_center(start: usize, forward: bool, links: &[Link], vertices: &[Vertex]) -> f64 {
    let mut cursor = start;
    for _ in 0..vertices.len() {
        let step = if forward {
            links.iter().find(|link| link.from == cursor)
        } else {
            links.iter().find(|link| link.to == cursor)
        };
        let Some(link) = step else {
            break;
        };
        cursor = if forward { link.to } else { link.from };
        if vertices[cursor].node.is_some() {
            return vertices[cursor].y + vertices[cursor].h / 2.0;
        }
    }
    vertices[start].y
}

fn gap_list(cards: &[(f64, f64)]) -> Vec<(f64, f64)> {
    if cards.is_empty() {
        return vec![(f64::NEG_INFINITY, f64::INFINITY)];
    }
    let mut gaps = vec![(f64::NEG_INFINITY, cards[0].0)];
    for pair in cards.windows(2) {
        gaps.push((pair[0].1, pair[1].0));
    }
    gaps.push((cards[cards.len() - 1].1, f64::INFINITY));
    gaps
}

fn best_gap(preferred: f64, source: f64, gaps: &[(f64, f64)]) -> usize {
    let mut best = 0usize;
    let mut best_score = f64::INFINITY;
    for (index, &(lo, hi)) in gaps.iter().enumerate() {
        if lo.is_finite() && hi.is_finite() && hi - lo < 2.0 {
            continue;
        }
        let edge = if !lo.is_finite() {
            hi
        } else if !hi.is_finite() {
            lo
        } else {
            preferred.clamp(lo, hi)
        };
        let mut score = (edge - preferred).abs();
        let toward_source = if source <= preferred {
            edge <= preferred + EPS
        } else {
            edge >= preferred - EPS
        };
        if !toward_source {
            score += 0.25;
        }
        if score < best_score {
            best_score = score;
            best = index;
        }
    }
    best
}

fn pack_gap(lo: f64, hi: f64, preferred: &[f64], sep: f64) -> Vec<f64> {
    let n = preferred.len();
    let sep = sep.max(1.0);
    if !lo.is_finite() && !hi.is_finite() {
        let mut ys = preferred.to_vec();
        for index in 1..n {
            if ys[index] < ys[index - 1] + sep {
                ys[index] = ys[index - 1] + sep;
            }
        }
        return ys;
    }
    if !lo.is_finite() {
        return (0..n).map(|index| hi - sep * (n - index) as f64).collect();
    }
    if !hi.is_finite() {
        return (0..n)
            .map(|index| lo + sep * (index as f64 + 1.0))
            .collect();
    }
    let margin = (sep * 0.5).min((hi - lo) / (n as f64 + 1.0)).max(0.5);
    let inner_lo = lo + margin;
    let inner_hi = (hi - margin).max(inner_lo);
    if n == 1 {
        return vec![preferred[0].clamp(inner_lo, inner_hi)];
    }
    let min_sep = sep.min((inner_hi - inner_lo) / (n as f64 - 1.0));
    let mut ys = vec![0.0; n];
    ys[0] = preferred[0].clamp(inner_lo, inner_hi - min_sep * (n as f64 - 1.0));
    for index in 1..n {
        let lower = ys[index - 1] + min_sep;
        let upper = inner_hi - min_sep * (n - 1 - index) as f64;
        ys[index] = preferred[index].clamp(lower, upper.max(lower));
    }
    ys
}

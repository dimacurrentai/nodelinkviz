//! Right-angle routes with quarter-circle bends.
//!
//! A wire between neighboring lanes leaves the right side of its source and
//! enters the left side of its target. Wires that share a side leave at
//! different points, spread along the flat part of the rounded rectangle and
//! ordered by the other end, so they do not cross as they leave the card. One
//! arrow on a side sits on the card's midline. Several arrows stay evenly
//! spaced and centered on that line, only as far apart as the gutter gap, and
//! closer together when the flat side is short. A card then slides up or down,
//! without crossing its neighbors, when that makes a wire into the next lane
//! horizontal.
//! When those ports are not on the same y, every bend in the gutter turns on
//! one vertical line, a corner-radius clear of the source lane, so the rounded
//! corner of the card stays visible and the arrows into the next lane start
//! together. The radius stays the requested quarter circle, shrunk only when
//! the segment itself is too short to hold it.
//!
//! A loop leaves the right side and comes back along the bottom. Its large
//! bend uses the same center as the card's rounded corner, one `edge_gap`
//! further out for each extra loop. When that side already carries another
//! arrow, the loop hangs under the card instead, so the two do not run
//! together. A wire that skips a lane and already runs outside every card it
//! crosses keeps one straight channel, not a staircase of those outside
//! points. A wire that returns to an earlier lane takes the top or the bottom
//! margin, whichever crosses fewer wires leaving its own lane, and the arrows
//! into a card keep that same vertical order.

use crate::arrange::Drawing;
use crate::arrange::Vertex;
use crate::Options;
use crate::Point;
use crate::Segment;
use std::collections::HashMap;

const EPS: f64 = 1e-6;

pub fn route(drawing: &mut Drawing, options: &Options) -> Vec<Vec<Segment>> {
    straighten(drawing, options);
    reseat(drawing, options);
    draw_paths(drawing, options)
}

fn draw_paths(drawing: &Drawing, options: &Options) -> Vec<Vec<Segment>> {
    let ports = assign_ports(drawing, options);
    let mut polylines = vec![Vec::new(); drawing.ends.len()];
    route_forward(&mut polylines, drawing, options, &ports);
    route_backward(&mut polylines, drawing, options, &ports);
    route_same_layer(&mut polylines, drawing, options, &ports);
    route_loops(&mut polylines, drawing, options, &ports);
    polylines
}

#[derive(Clone)]
struct Bend {
    edge: usize,
    step: usize,
    start_y: f64,
    end_y: f64,
    slot_x: f64,
    /// Radius of the bend that enters the vertical track.
    entry_r: f64,
}

fn route_forward(
    paths: &mut [Vec<Segment>],
    drawing: &Drawing,
    options: &Options,
    ports: &HashMap<(usize, usize), f64>,
) {
    let mut grouped: Vec<Vec<(usize, usize)>> = vec![Vec::new(); drawing.ends.len()];
    for link in &drawing.links {
        grouped[link.edge].push((link.from, link.to));
    }
    let mut channels: Vec<Vec<Bend>> = (0..drawing.lane_left.len()).map(|_| Vec::new()).collect();
    for (edge, steps) in grouped.iter().enumerate() {
        for (step, &(from, to)) in steps.iter().enumerate() {
            let start = east_port(
                &drawing.vertices[from],
                port_y(ports, edge, from, &drawing.vertices[from]),
            );
            let end = west_port(
                &drawing.vertices[to],
                port_y(ports, edge, to, &drawing.vertices[to]),
            );
            if (start.y - end.y).abs() <= EPS {
                continue;
            }
            channels[drawing.vertices[from].layer].push(Bend {
                edge,
                step,
                start_y: start.y,
                end_y: end.y,
                slot_x: 0.0,
                entry_r: options.bend_radius,
            });
        }
    }
    for (layer, bends) in channels.iter_mut().enumerate() {
        if bends.is_empty() {
            continue;
        }
        let right = drawing
            .lane_left
            .get(layer + 1)
            .copied()
            .unwrap_or(drawing.lane_right[layer]);
        // Nested quarter circles when the ports are close. One shared spine,
        // clear of the card, when they have room to turn without piling up.
        if ports_share_a_spine(bends, options.bend_radius) {
            let exit_x = drawing.lane_right[layer] + options.bend_radius;
            for bend in bends.iter_mut() {
                bend.slot_x = exit_x;
                bend.entry_r = options.bend_radius;
            }
        } else {
            place_tracks(bends, drawing.lane_right[layer], right, options);
        }
    }
    for (edge, steps) in grouped.into_iter().enumerate() {
        if steps.is_empty() {
            continue;
        }
        let origin = steps[0].0;
        let mut poly = Poly::new(east_port(
            &drawing.vertices[origin],
            port_y(ports, edge, origin, &drawing.vertices[origin]),
        ));
        for (step, (from, to)) in steps.iter().copied().enumerate() {
            let end = west_port(
                &drawing.vertices[to],
                port_y(ports, edge, to, &drawing.vertices[to]),
            );
            if let Some(bend) = channels[drawing.vertices[from].layer]
                .iter()
                .find(|bend| bend.edge == edge && bend.step == step)
            {
                let y = poly.points.last().map(|point| point.y).unwrap_or(end.y);
                poly.push(Point { x: bend.slot_x, y }, bend.entry_r);
                poly.push(
                    Point {
                        x: bend.slot_x,
                        y: end.y,
                    },
                    options.bend_radius,
                );
            }
            poly.push(end, 0.0);
        }
        paths[edge] = poly.fillet();
    }
}

/// Close ports keep separate nested arcs. A wider gap can share one spine.
fn ports_share_a_spine(bends: &[Bend], radius: f64) -> bool {
    let mut marks = Vec::new();
    for bend in bends {
        marks.push(bend.start_y);
        marks.push(bend.end_y);
    }
    marks.sort_by(|left, right| left.partial_cmp(right).unwrap());
    let mut closest = f64::INFINITY;
    for pair in marks.windows(2) {
        let gap = pair[1] - pair[0];
        if gap > EPS {
            closest = closest.min(gap);
        }
    }
    closest + EPS >= radius
}

/// Give the leftmost trunks one shared center when the gutter can hold them.
///
/// The trunks first get their crossing-light order. The joint is the longest
/// run from the left of that order that turns one way and nests: each arc
/// wraps the one before it. Every other bend keeps a packed track to the right
/// and the ordinary bend radius.
fn place_tracks(bends: &mut [Bend], left: f64, right: f64, options: &Options) {
    let order = trunk_order(bends);
    let mut claimed = vec![false; bends.len()];
    let mut free_left = left;
    if let Some((joint, downward)) = leading_joint(&order, bends, right - left, options) {
        if lay_joint(&joint, bends, left, right, downward, options) {
            for index in &joint {
                claimed[*index] = true;
            }
            free_left = joint
                .iter()
                .map(|&index| bends[index].slot_x)
                .fold(left, f64::max);
        }
    }
    let rest: Vec<usize> = (0..bends.len()).filter(|&index| !claimed[index]).collect();
    if rest.is_empty() {
        return;
    }
    let mut loose: Vec<Bend> = rest.iter().map(|&index| bends[index].clone()).collect();
    assign_slots(&mut loose, free_left, right, options.edge_gap);
    for (slot, &index) in rest.iter().enumerate() {
        bends[index].slot_x = loose[slot].slot_x;
        bends[index].entry_r = options.bend_radius;
    }
}

/// The longest prefix of `order` that can share one center. Its radii grow
/// left to right, the same way the order runs.
fn leading_joint(
    order: &[usize],
    bends: &[Bend],
    width: f64,
    options: &Options,
) -> Option<(Vec<usize>, bool)> {
    let first = *order.first()?;
    let downward = bends[first].end_y > bends[first].start_y;
    let mut best: Option<Vec<usize>> = None;
    for length in 2..=order.len() {
        let run = &order[..length];
        let same_way = run
            .iter()
            .all(|&index| (bends[index].end_y > bends[index].start_y) == downward);
        if !same_way || !joint_fits(run, bends, downward, width, options) {
            break;
        }
        // The radius grows with the start's distance from the inner start,
        // so along the order the starts must move away from the inside.
        let nested = run.windows(2).all(|pair| {
            if downward {
                bends[pair[1]].start_y < bends[pair[0]].start_y
            } else {
                bends[pair[1]].start_y > bends[pair[0]].start_y
            }
        });
        if !nested {
            break;
        }
        best = Some(run.to_vec());
    }
    best.map(|run| (run, downward))
}

fn joint_fits(
    indices: &[usize],
    bends: &[Bend],
    downward: bool,
    width: f64,
    options: &Options,
) -> bool {
    if indices.len() < 2 || width <= options.edge_gap + options.bend_radius {
        return false;
    }
    let inner = inner_y(indices, bends, downward);
    for pair in indices.windows(2) {
        if (bends[pair[0]].start_y - bends[pair[1]].start_y).abs() < options.edge_gap - EPS {
            return false;
        }
    }
    for &index in indices {
        let radius = options.bend_radius + (bends[index].start_y - inner).abs();
        let travel = (bends[index].end_y - bends[index].start_y).abs();
        if radius > width - options.edge_gap || travel < radius + options.bend_radius - EPS {
            return false;
        }
    }
    true
}

fn lay_joint(
    indices: &[usize],
    bends: &mut [Bend],
    left: f64,
    right: f64,
    downward: bool,
    options: &Options,
) -> bool {
    if !joint_fits(indices, bends, downward, right - left, options) {
        return false;
    }
    let inner = inner_y(indices, bends, downward);
    for &index in indices {
        let radius = options.bend_radius + (bends[index].start_y - inner).abs();
        bends[index].entry_r = radius;
        bends[index].slot_x = left + radius;
    }
    true
}

fn inner_y(indices: &[usize], bends: &[Bend], downward: bool) -> f64 {
    let mut y = bends[indices[0]].start_y;
    for &index in &indices[1..] {
        y = if downward {
            y.max(bends[index].start_y)
        } else {
            y.min(bends[index].start_y)
        };
    }
    y
}

/// Order trunks so one wire's horizontal run misses the other's vertical.
///
/// A pair whose ends both sit inside the other wire's vertical span cannot
/// be separated this way; that constraint is left out and the wires may cross.
fn assign_slots(bends: &mut [Bend], left: f64, right: f64, gap: f64) {
    if bends.is_empty() {
        return;
    }
    // Trunks that share no height may share a column. Others keep the order.
    let order = trunk_order(bends);
    let mut column = vec![0usize; bends.len()];
    let mut placed: Vec<usize> = Vec::with_capacity(bends.len());
    for index in order {
        let mut at = 1;
        for &other in &placed {
            if y_overlap(&bends[index], &bends[other]) {
                at = at.max(column[other] + 1);
            }
        }
        column[index] = at;
        placed.push(index);
    }
    let columns = column.iter().copied().max().unwrap_or(1);
    let room = (right - left).max(gap);
    let step = gap.min(room / (columns as f64 + 1.0));
    for (index, bend) in bends.iter_mut().enumerate() {
        bend.slot_x = left + step * column[index] as f64;
    }
}

/// A left-to-right order of the trunks with as few crossings as the local
/// search finds.
///
/// Two trunks that share some height cross once for each horizontal run that
/// meets the other trunk: the run into a trunk comes from the left, the run
/// out of it goes to the right. `cost[a][b]` counts those crossings when `a`
/// stands left of `b`. The order starts from the pairs that agree, then moves
/// one trunk at a time to its cheapest place until nothing improves.
fn trunk_order(bends: &[Bend]) -> Vec<usize> {
    let n = bends.len();
    let mut cost = vec![vec![0u32; n]; n];
    for a in 0..n {
        for b in 0..n {
            if a != b {
                cost[a][b] = u32::from(contains_y(&bends[b], bends[a].end_y))
                    + u32::from(contains_y(&bends[a], bends[b].start_y));
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    // Wins first: a trunk that should stand left of many others starts left.
    let wins: Vec<i64> = (0..n)
        .map(|a| {
            (0..n)
                .filter(|&b| b != a)
                .map(|b| i64::from(cost[b][a]) - i64::from(cost[a][b]))
                .sum()
        })
        .collect();
    order.sort_by(|&left, &right| {
        wins[right]
            .cmp(&wins[left])
            .then(
                bends[left]
                    .start_y
                    .partial_cmp(&bends[right].start_y)
                    .unwrap(),
            )
            .then(left.cmp(&right))
    });
    for _ in 0..n.max(1) * 2 {
        let mut improved = false;
        for from in 0..n {
            let moving = order[from];
            let mut rest = order.clone();
            rest.remove(from);
            // Cost of `moving` at each slot: pairs to its left pay cost[x][moving],
            // pairs to its right pay cost[moving][x].
            let mut right_cost: u32 = rest.iter().map(|&other| cost[moving][other]).sum();
            let mut best = (right_cost, 0usize);
            let mut current = None;
            for (slot, &other) in rest.iter().enumerate() {
                right_cost = right_cost - cost[moving][other] + cost[other][moving];
                if right_cost < best.0 {
                    best = (right_cost, slot + 1);
                }
                if slot + 1 == from {
                    current = Some(right_cost);
                }
            }
            let here = if from == 0 {
                rest.iter().map(|&other| cost[moving][other]).sum()
            } else {
                current.unwrap_or(u32::MAX)
            };
            if best.0 < here {
                rest.insert(best.1, moving);
                order = rest;
                improved = true;
            }
        }
        if !improved {
            break;
        }
    }
    order
}

fn contains_y(bend: &Bend, y: f64) -> bool {
    let lo = bend.start_y.min(bend.end_y);
    let hi = bend.start_y.max(bend.end_y);
    y > lo + EPS && y < hi - EPS
}

fn y_overlap(left: &Bend, right: &Bend) -> bool {
    let left_lo = left.start_y.min(left.end_y);
    let left_hi = left.start_y.max(left.end_y);
    let right_lo = right.start_y.min(right.end_y);
    let right_hi = right.start_y.max(right.end_y);
    left_hi > right_lo + EPS && right_hi > left_lo + EPS
}

fn track_x(index: usize, count: usize, left: f64, right: f64, gap: f64, from_left: bool) -> f64 {
    let inner = right - left;
    if inner <= EPS {
        return if from_left { left } else { right };
    }
    let slots = count as f64;
    let step = if gap * (slots + 1.0) > inner {
        inner / (slots + 1.0)
    } else {
        gap
    };
    if from_left {
        left + step * (index as f64 + 1.0)
    } else {
        right - step * (index as f64 + 1.0)
    }
}

fn route_backward(
    paths: &mut [Vec<Segment>],
    drawing: &Drawing,
    options: &Options,
    ports: &HashMap<(usize, usize), f64>,
) {
    let (above, below) = backward_margins(drawing);
    route_margin(paths, drawing, options, ports, &above, min_y(drawing), true);
    route_margin(
        paths,
        drawing,
        options,
        ports,
        &below,
        max_y(drawing),
        false,
    );
}

/// One backward wire, drawn in the top margin or the bottom margin.
///
/// `above` uses tracks whose inner wire is the first edge. `below` uses the
/// reverse, so the inner wire is the last edge. That matches the port order
/// from [`backward_margins`]: the inner track meets the port nearest the
/// margin it came from, and the verticals do not cross on the way in.
fn route_margin(
    paths: &mut [Vec<Segment>],
    drawing: &Drawing,
    options: &Options,
    ports: &HashMap<(usize, usize), f64>,
    edges: &[usize],
    margin: f64,
    above: bool,
) {
    if edges.is_empty() {
        return;
    }
    let count = edges.len();
    for (index, &edge) in edges.iter().enumerate() {
        let track = if above { index } else { count - 1 - index };
        let (source, target) = drawing.ends[edge];
        let from = &drawing.vertices[drawing.real[source]];
        let to = &drawing.vertices[drawing.real[target]];
        let up = side_x(drawing, from.layer, track, count, options.edge_gap, true);
        let down = side_x(drawing, to.layer, track, count, options.edge_gap, false);
        let step = options.edge_gap * (track as f64 + 1.0);
        let gutter = if above { margin - step } else { margin + step };
        // The gutter corners of one margin share a center: the radius grows
        // with the track, and both the track x and the gutter y step by edge_gap.
        let shared = step;
        let from_index = drawing.real[source];
        let to_index = drawing.real[target];
        let start = east_port(from, port_y(ports, edge, from_index, from));
        let end = west_port(to, port_y(ports, edge, to_index, to));
        let mut poly = Poly::new(start);
        poly.push(Point { x: up, y: start.y }, options.bend_radius);
        poly.push(Point { x: up, y: gutter }, shared);
        poly.push(Point { x: down, y: gutter }, shared);
        poly.push(Point { x: down, y: end.y }, options.bend_radius);
        poly.push(end, 0.0);
        paths[edge] = poly.fillet();
    }
}

/// Backward wires split into the top margin and the bottom margin.
///
/// Each list is ordered by the source's vertical center, top to bottom. The
/// top list's first wire is the inner track and takes the upper port. The
/// bottom list's last wire is the inner track and takes the lower port.
fn backward_margins(drawing: &Drawing) -> (Vec<usize>, Vec<usize>) {
    let mut above = Vec::new();
    let mut below = Vec::new();
    for &edge in &drawing.backward {
        let (source, _) = drawing.ends[edge];
        let y = center_y(&drawing.vertices[drawing.real[source]]);
        if routes_below(drawing, edge) {
            below.push((edge, y));
        } else {
            above.push((edge, y));
        }
    }
    let by_height = |left: &(usize, f64), right: &(usize, f64)| {
        left.1
            .partial_cmp(&right.1)
            .unwrap()
            .then(left.0.cmp(&right.0))
    };
    above.sort_by(by_height);
    below.sort_by(by_height);
    (
        above.into_iter().map(|(edge, _)| edge).collect(),
        below.into_iter().map(|(edge, _)| edge).collect(),
    )
}

/// A wire that returns to an earlier lane pays for every forward wire it would
/// cross beside its source. The cheaper margin wins. A tie stays on top.
fn routes_below(drawing: &Drawing, edge: usize) -> bool {
    let (source, _) = drawing.ends[edge];
    let from = drawing.real[source];
    let layer = drawing.vertices[from].layer;
    let y = center_y(&drawing.vertices[from]);
    let mut climbing = 0usize;
    let mut dropping = 0usize;
    for link in &drawing.links {
        let src = &drawing.vertices[link.from];
        if src.node.is_none() || src.layer != layer || link.from == from {
            continue;
        }
        let other = center_y(src);
        if other < y - EPS {
            climbing += 1;
        } else if other > y + EPS {
            dropping += 1;
        }
    }
    dropping < climbing
}

fn route_same_layer(
    paths: &mut [Vec<Segment>],
    drawing: &Drawing,
    options: &Options,
    ports: &HashMap<(usize, usize), f64>,
) {
    let mut per_lane: Vec<Vec<usize>> = vec![Vec::new(); drawing.lane_left.len()];
    for &edge in &drawing.same_layer {
        let (source, _) = drawing.ends[edge];
        per_lane[drawing.vertices[drawing.real[source]].layer].push(edge);
    }
    for (layer, edges) in per_lane.iter().enumerate() {
        let count = edges.len().max(1);
        for (track, &edge) in edges.iter().enumerate() {
            let (source, target) = drawing.ends[edge];
            let from = &drawing.vertices[drawing.real[source]];
            let to = &drawing.vertices[drawing.real[target]];
            let x = side_x(drawing, layer, track, count, options.edge_gap, true);
            let from_index = drawing.real[source];
            let to_index = drawing.real[target];
            let start = east_port(from, port_y(ports, edge, from_index, from));
            let end = east_port(to, port_y(ports, edge, to_index, to));
            let mut poly = Poly::new(start);
            poly.push(Point { x, y: start.y }, options.bend_radius);
            poly.push(Point { x, y: end.y }, options.bend_radius);
            poly.push(end, 0.0);
            paths[edge] = poly.fillet();
        }
    }
}

fn route_loops(
    paths: &mut [Vec<Segment>],
    drawing: &Drawing,
    options: &Options,
    ports: &HashMap<(usize, usize), f64>,
) {
    let mut per_lane: Vec<Vec<usize>> = vec![Vec::new(); drawing.lane_left.len()];
    for &edge in &drawing.loops {
        let (source, _) = drawing.ends[edge];
        per_lane[drawing.vertices[drawing.real[source]].layer].push(edge);
    }
    for edges in &per_lane {
        let count = edges.len();
        for (track, &edge) in edges.iter().enumerate() {
            let (source, _) = drawing.ends[edge];
            let index = drawing.real[source];
            let node = &drawing.vertices[index];
            if east_busy(drawing, index) {
                let place = edges
                    .iter()
                    .take(track)
                    .filter(|other| drawing.ends[**other].0 == source)
                    .count();
                paths[edge] = loop_under(node, place, options);
                continue;
            }
            let pad = options.edge_gap * (track as f64 + 1.0);
            let start = east_port(node, port_y(ports, edge, index, node));
            let end_x = if count == 1 {
                node.x + node.w / 2.0
            } else {
                let left = node.x + node.radius;
                let right = node.x + node.w - node.radius;
                left + (right - left) * track as f64 / (count as f64 - 1.0)
            };
            let end = Point {
                x: end_x,
                y: node.y + node.h,
            };
            paths[edge] = loop_around_corner(node, pad, options.bend_radius, start, end);
        }
    }
}

/// A U under the card. Used when an arrow already leaves the right side, so the
/// loop does not share that corner.
fn loop_under(node: &Vertex, track: usize, options: &Options) -> Vec<Segment> {
    let pad = options.edge_gap * (track as f64 + 1.0);
    let bottom = node.y + node.h;
    let left = node.x + node.radius;
    let right = (node.x + node.w - node.radius).max(left);
    let mid = (left + right) / 2.0;
    let half = (options.edge_gap * 0.5).min((right - left) / 2.0);
    let x_out = (mid + half).min(right);
    let x_in = (mid - half).max(left);
    let y = bottom + pad;
    let mut poly = Poly::new(Point {
        x: x_out,
        y: bottom,
    });
    poly.push(Point { x: x_out, y }, options.bend_radius);
    poly.push(Point { x: x_in, y }, options.bend_radius);
    poly.push(Point { x: x_in, y: bottom }, 0.0);
    poly.fillet()
}

/// The right side already carries a wire to another card.
fn east_busy(drawing: &Drawing, index: usize) -> bool {
    if drawing.links.iter().any(|link| link.from == index) {
        return true;
    }
    let Some(node) = drawing.vertices[index].node else {
        return false;
    };
    drawing
        .backward
        .iter()
        .chain(drawing.same_layer.iter())
        .any(|&edge| drawing.ends[edge].0 == node)
}

/// Quarter circle around the card's bottom-right corner, `pad` outside it.
fn loop_around_corner(
    node: &Vertex,
    pad: f64,
    bend_radius: f64,
    port: Point,
    end: Point,
) -> Vec<Segment> {
    let cx = node.x + node.w - node.radius;
    let cy = node.y + node.h - node.radius;
    let arc_r = node.radius + pad;
    let east = Point {
        x: cx + arc_r,
        y: cy,
    };
    let south = Point {
        x: cx,
        y: cy + arc_r,
    };
    let bottom = Point { x: end.x, y: end.y };
    let mut poly = Poly::new(port);
    // Reach the east tangent. A small fillet only if the side of the card has room.
    let stem = Point {
        x: east.x,
        y: port.y,
    };
    let side = (cy - port.y).abs();
    let stem_r = if side >= bend_radius + EPS {
        bend_radius.min(side / 2.0)
    } else {
        0.0
    };
    poly.push(stem, stem_r);
    poly.push(east, 0.0);
    let mut segments = poly.fillet();
    segments.push(Segment::Arc {
        x: south.x,
        y: south.y,
        cx,
        cy,
        radius: arc_r,
        clockwise: true,
    });
    let mut tail = Poly::new(south);
    tail.push(
        Point {
            x: bottom.x,
            y: south.y,
        },
        0.0,
    );
    tail.push(bottom, 0.0);
    segments.extend(tail.fillet().into_iter().skip(1));
    segments
}

fn side_x(
    drawing: &Drawing,
    layer: usize,
    track: usize,
    count: usize,
    gap: f64,
    to_the_right: bool,
) -> f64 {
    if to_the_right {
        let left = drawing.lane_right[layer];
        let right = drawing
            .lane_left
            .get(layer + 1)
            .copied()
            .unwrap_or(left + gap * (count as f64 + 1.0));
        track_x(track, count, left, right, gap, true)
    } else {
        let right = drawing.lane_left[layer];
        let left = layer
            .checked_sub(1)
            .map(|previous| drawing.lane_right[previous])
            .unwrap_or(right - gap * (count as f64 + 1.0));
        track_x(track, count, left, right, gap, false)
    }
}

/// Slide cards so a wire into the next lane can stay horizontal.
///
/// The last lane stays put. Each earlier card moves to the nearest port on
/// the card it points at, and only when the move is at most half the card's
/// height and still leaves `node_gap` between neighbors. Long diagonals keep
/// their bends.
fn straighten(drawing: &mut Drawing, options: &Options) {
    let layer_count = drawing.lane_left.len();
    for _ in 0..4 {
        if !nudge_once(drawing, options, layer_count) {
            break;
        }
        reseat(drawing, options);
    }
}

fn nudge_once(drawing: &mut Drawing, options: &Options, layer_count: usize) -> bool {
    let mut by_layer: Vec<Vec<usize>> = vec![Vec::new(); layer_count];
    for (index, vertex) in drawing.vertices.iter().enumerate() {
        if vertex.node.is_some() {
            by_layer[vertex.layer].push(index);
        }
    }
    for group in &mut by_layer {
        group.sort_by(|&left, &right| {
            drawing.vertices[left]
                .y
                .partial_cmp(&drawing.vertices[right].y)
                .unwrap()
                .then(left.cmp(&right))
        });
    }
    let mut moved = false;
    for layer in (0..layer_count.saturating_sub(1)).rev() {
        let ports = assign_ports(drawing, options);
        let mut proposals = Vec::new();
        for &source in &by_layer[layer] {
            let limit = drawing.vertices[source].h * 0.5;
            let mut best: Option<f64> = None;
            for link in &drawing.links {
                if link.from != source || drawing.vertices[link.to].node.is_none() {
                    continue;
                }
                if drawing.vertices[link.to].layer != layer + 1 {
                    continue;
                }
                let Some(&start) = ports.get(&(link.edge, source)) else {
                    continue;
                };
                let Some(&end) = ports.get(&(link.edge, link.to)) else {
                    continue;
                };
                let delta = end - start;
                if delta.abs() <= EPS || delta.abs() > limit {
                    continue;
                }
                if best
                    .map(|current| delta.abs() < current.abs())
                    .unwrap_or(true)
                {
                    best = Some(delta);
                }
            }
            if let Some(delta) = best {
                proposals.push((source, delta));
            }
        }
        proposals.sort_by(|left, right| left.1.abs().partial_cmp(&right.1.abs()).unwrap());
        let mut applied: HashMap<usize, f64> = HashMap::new();
        for (source, delta) in proposals {
            applied.insert(source, delta);
            if !lane_fits(
                &by_layer[layer],
                &applied,
                &drawing.vertices,
                options.node_gap,
            ) {
                applied.remove(&source);
                continue;
            }
            drawing.vertices[source].y += delta;
            moved = true;
        }
        if moved {
            reseat(drawing, options);
        }
    }
    moved
}

fn lane_fits(
    members: &[usize],
    shifts: &HashMap<usize, f64>,
    vertices: &[Vertex],
    gap: f64,
) -> bool {
    let mut boxes: Vec<(f64, f64)> = members
        .iter()
        .map(|&index| {
            let vertex = &vertices[index];
            let y = vertex.y + shifts.get(&index).copied().unwrap_or(0.0);
            (y, y + vertex.h)
        })
        .collect();
    boxes.sort_by(|left, right| left.0.partial_cmp(&right.0).unwrap());
    boxes
        .windows(2)
        .all(|pair| pair[1].0 + EPS >= pair[0].1 + gap)
}

fn reseat(drawing: &mut Drawing, options: &Options) {
    let mut reals: Vec<Vec<usize>> = vec![Vec::new(); drawing.lane_left.len()];
    for (index, vertex) in drawing.vertices.iter().enumerate() {
        if vertex.node.is_some() {
            reals[vertex.layer].push(index);
        }
    }
    for group in &mut reals {
        group.sort_by(|&left, &right| {
            drawing.vertices[left]
                .y
                .partial_cmp(&drawing.vertices[right].y)
                .unwrap()
                .then(left.cmp(&right))
        });
    }
    crate::arrange::seat_spacers(
        &mut drawing.vertices,
        &reals,
        &drawing.links,
        options.edge_gap,
    );
    align_long_wires(drawing, options.edge_gap);
}

/// One y for a wire that already runs outside every card it crosses.
///
/// Each lane had seated that wire just outside its own card, so a card that
/// sits lower pushed the next step down and the wire became a staircase. The
/// furthest of those seats clears every card, and that is the channel.
fn align_long_wires(drawing: &mut Drawing, gap: f64) {
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); drawing.ends.len()];
    for link in &drawing.links {
        if drawing.vertices[link.from].node.is_none() {
            groups[link.edge].push(link.from);
        }
        if drawing.vertices[link.to].node.is_none() {
            groups[link.edge].push(link.to);
        }
    }
    let mut above = Vec::new();
    let mut below = Vec::new();
    for (edge, spacers) in groups.into_iter().enumerate() {
        let mut seen = Vec::new();
        for spacer in spacers {
            if !seen.contains(&spacer) {
                seen.push(spacer);
            }
        }
        if seen.len() < 2 {
            continue;
        }
        match outer_side(drawing, &seen) {
            Some(true) => {
                let y = seen
                    .iter()
                    .map(|&spacer| drawing.vertices[spacer].y)
                    .fold(f64::INFINITY, f64::min);
                above.push(Channel {
                    edge,
                    spacers: seen,
                    y,
                });
            }
            Some(false) => {
                let y = seen
                    .iter()
                    .map(|&spacer| drawing.vertices[spacer].y)
                    .fold(f64::NEG_INFINITY, f64::max);
                below.push(Channel {
                    edge,
                    spacers: seen,
                    y,
                });
            }
            None => {}
        }
    }
    spread_channels(&mut above, gap, true);
    spread_channels(&mut below, gap, false);
    for channel in above.into_iter().chain(below) {
        for spacer in channel.spacers {
            drawing.vertices[spacer].y = channel.y;
        }
    }
}

struct Channel {
    edge: usize,
    spacers: Vec<usize>,
    y: f64,
}

fn spread_channels(channels: &mut [Channel], gap: f64, above: bool) {
    channels.sort_by(|left, right| {
        let order = if above {
            right.y.partial_cmp(&left.y).unwrap()
        } else {
            left.y.partial_cmp(&right.y).unwrap()
        };
        order.then(left.edge.cmp(&right.edge))
    });
    let gap = gap.max(1.0);
    for index in 1..channels.len() {
        let limit = if above {
            channels[index - 1].y - gap
        } else {
            channels[index - 1].y + gap
        };
        let crowded = if above {
            channels[index].y > limit - EPS
        } else {
            channels[index].y < limit + EPS
        };
        if crowded {
            channels[index].y = limit;
        }
    }
}

enum Seat {
    Above,
    Below,
    Interior,
    Flex,
}

fn outer_side(drawing: &Drawing, spacers: &[usize]) -> Option<bool> {
    let mut side: Option<bool> = None;
    for &spacer in spacers {
        match spacer_seat(drawing, spacer) {
            Seat::Flex => {}
            Seat::Interior => return None,
            Seat::Above => {
                if side == Some(false) {
                    return None;
                }
                side = Some(true);
            }
            Seat::Below => {
                if side == Some(true) {
                    return None;
                }
                side = Some(false);
            }
        }
    }
    side
}

fn spacer_seat(drawing: &Drawing, spacer: usize) -> Seat {
    let y = drawing.vertices[spacer].y;
    let layer = drawing.vertices[spacer].layer;
    let mut top = f64::INFINITY;
    let mut bottom = f64::NEG_INFINITY;
    let mut any = false;
    for vertex in &drawing.vertices {
        if vertex.layer == layer && vertex.node.is_some() {
            any = true;
            top = top.min(vertex.y);
            bottom = bottom.max(vertex.y + vertex.h);
        }
    }
    if !any {
        return Seat::Flex;
    }
    if y <= top + EPS {
        Seat::Above
    } else if y >= bottom - EPS {
        Seat::Below
    } else {
        Seat::Interior
    }
}

fn min_y(drawing: &Drawing) -> f64 {
    drawing
        .vertices
        .iter()
        .map(|vertex| vertex.y)
        .fold(0.0, f64::min)
}

fn max_y(drawing: &Drawing) -> f64 {
    drawing
        .vertices
        .iter()
        .map(|vertex| vertex.y + vertex.h)
        .fold(0.0, f64::max)
}

#[derive(Clone)]
struct Attach {
    edge: usize,
    ideal: f64,
    /// Layer span of the whole wire. Used only to keep the order stable.
    span: usize,
    /// A loop is placed on its own, not in the centered row of arrows.
    looped: bool,
}

fn assign_ports(drawing: &Drawing, options: &Options) -> HashMap<(usize, usize), f64> {
    let mut east: Vec<Vec<Attach>> = vec![Vec::new(); drawing.vertices.len()];
    let mut west: Vec<Vec<Attach>> = vec![Vec::new(); drawing.vertices.len()];
    for link in &drawing.links {
        let from = &drawing.vertices[link.from];
        let to = &drawing.vertices[link.to];
        let span = edge_span(drawing, link.edge);
        if from.node.is_some() {
            east[link.from].push(Attach {
                edge: link.edge,
                ideal: center_y(to),
                span,
                looped: false,
            });
        }
        if to.node.is_some() {
            west[link.to].push(Attach {
                edge: link.edge,
                ideal: center_y(from),
                span,
                looped: false,
            });
        }
    }
    let (above, below) = backward_margins(drawing);
    let mut arrival = HashMap::new();
    for (rank, &edge) in above.iter().enumerate() {
        // Upper sources first, so the inner track takes the upper port.
        arrival.insert(edge, -1_000_000.0 + rank as f64);
    }
    for (rank, &edge) in below.iter().enumerate() {
        // Lower sources last, so the inner track takes the lower port.
        arrival.insert(edge, 1_000_000.0 + rank as f64);
    }
    for &edge in &drawing.backward {
        let (source, target) = drawing.ends[edge];
        let from = drawing.real[source];
        let to = drawing.real[target];
        east[from].push(Attach {
            edge,
            ideal: center_y(&drawing.vertices[to]),
            span: edge_span(drawing, edge),
            looped: false,
        });
        west[to].push(Attach {
            edge,
            ideal: arrival[&edge],
            span: edge_span(drawing, edge),
            looped: false,
        });
    }
    for &edge in &drawing.same_layer {
        let (source, target) = drawing.ends[edge];
        let from = drawing.real[source];
        let to = drawing.real[target];
        east[from].push(Attach {
            edge,
            ideal: center_y(&drawing.vertices[to]),
            span: 0,
            looped: false,
        });
        east[to].push(Attach {
            edge,
            ideal: center_y(&drawing.vertices[from]),
            span: 0,
            looped: false,
        });
    }
    for &edge in &drawing.loops {
        let (source, _) = drawing.ends[edge];
        let index = drawing.real[source];
        if east_busy(drawing, index) {
            continue;
        }
        let node = &drawing.vertices[index];
        east[index].push(Attach {
            edge,
            ideal: node.y + node.h,
            span: usize::MAX,
            looped: true,
        });
    }

    let mut ports = HashMap::new();
    for (index, vertex) in drawing.vertices.iter().enumerate() {
        if vertex.node.is_none() {
            continue;
        }
        let top = vertex.y + vertex.radius;
        let bot = vertex.y + vertex.h - vertex.radius;
        for (edge, y) in spread(&east[index], top, bot, options.edge_gap) {
            ports.insert((edge, index), y);
        }
        for (edge, y) in spread(&west[index], top, bot, options.edge_gap) {
            ports.insert((edge, index), y);
        }
    }
    ports
}

fn edge_span(drawing: &Drawing, edge: usize) -> usize {
    let (source, target) = drawing.ends[edge];
    drawing.vertices[drawing.real[source]]
        .layer
        .abs_diff(drawing.vertices[drawing.real[target]].layer)
}

fn center_y(vertex: &Vertex) -> f64 {
    vertex.y + vertex.h / 2.0
}

/// One arrow sits on the midline. Several keep their vertical order and sit
/// an even step apart around that line. A loop keeps the height it asked for.
fn spread(items: &[Attach], top: f64, bot: f64, gap: f64) -> Vec<(usize, f64)> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut arrows = Vec::new();
    let mut loops = Vec::new();
    for item in items {
        if item.looped {
            loops.push(item.clone());
        } else {
            arrows.push(item.clone());
        }
    }
    arrows.sort_by(|left, right| {
        left.ideal
            .partial_cmp(&right.ideal)
            .unwrap()
            .then(left.span.cmp(&right.span))
            .then(left.edge.cmp(&right.edge))
    });
    let mut placed: Vec<(usize, f64)> = arrows
        .iter()
        .map(|item| item.edge)
        .zip(centered_ys(arrows.len(), top, bot, gap))
        .collect();
    let low = top.min(bot);
    let high = top.max(bot);
    for item in loops {
        placed.push((item.edge, item.ideal.clamp(low, high)));
    }
    placed
}

/// Equal steps around the card's midline. The step is the gutter gap when the
/// flat side can hold it, and smaller when it cannot.
fn centered_ys(count: usize, top: f64, bot: f64, gap: f64) -> Vec<f64> {
    let mid = (top + bot) / 2.0;
    if count == 0 {
        return Vec::new();
    }
    if count == 1 || (bot - top).abs() <= EPS {
        return vec![mid];
    }
    let room = (bot - top) / (count as f64 - 1.0);
    let step = if gap > EPS { room.min(gap) } else { room };
    let first = mid - step * (count as f64 - 1.0) / 2.0;
    (0..count)
        .map(|place| first + step * place as f64)
        .collect()
}

fn port_y(ports: &HashMap<(usize, usize), f64>, edge: usize, vertex: usize, node: &Vertex) -> f64 {
    ports
        .get(&(edge, vertex))
        .copied()
        .unwrap_or(node.y + node.h / 2.0)
}

fn east_port(vertex: &Vertex, y: f64) -> Point {
    Point {
        x: vertex.x + vertex.w,
        y,
    }
}

fn west_port(vertex: &Vertex, y: f64) -> Point {
    Point { x: vertex.x, y }
}

struct Poly {
    points: Vec<Point>,
    radii: Vec<f64>,
}

impl Poly {
    fn new(start: Point) -> Self {
        Self {
            points: vec![start],
            radii: vec![0.0],
        }
    }

    fn push(&mut self, point: Point, radius: f64) {
        if self
            .points
            .last()
            .is_some_and(|previous| near(previous, &point))
        {
            return;
        }
        self.points.push(point);
        self.radii.push(radius);
    }

    fn fillet(&self) -> Vec<Segment> {
        let radius = fit_radii(&self.points, &self.radii);
        let mut out = vec![Segment::Line {
            x: self.points[0].x,
            y: self.points[0].y,
        }];
        let last = self.points.len() - 1;
        for index in 1..last {
            let previous = self.points[index - 1];
            let corner = self.points[index];
            let next = self.points[index + 1];
            let into = direction(previous, corner);
            let out_of = direction(corner, next);
            let cross = into.x * out_of.y - into.y * out_of.x;
            let radius = radius[index];
            if into.x.abs() + into.y.abs() <= EPS
                || out_of.x.abs() + out_of.y.abs() <= EPS
                || cross.abs() <= EPS
                || radius <= EPS
            {
                push_line(&mut out, corner);
                continue;
            }
            let tangent_in = Point {
                x: corner.x - into.x * radius,
                y: corner.y - into.y * radius,
            };
            let tangent_out = Point {
                x: corner.x + out_of.x * radius,
                y: corner.y + out_of.y * radius,
            };
            push_line(&mut out, tangent_in);
            out.push(Segment::Arc {
                x: tangent_out.x,
                y: tangent_out.y,
                cx: corner.x - into.x * radius + out_of.x * radius,
                cy: corner.y - into.y * radius + out_of.y * radius,
                radius,
                clockwise: cross > 0.0,
            });
        }
        if last > 0 {
            push_line(&mut out, self.points[last]);
        }
        out
    }
}

fn fit_radii(points: &[Point], requested: &[f64]) -> Vec<f64> {
    let mut radius = requested.to_vec();
    for _ in 0..points.len() {
        let mut changed = false;
        for index in 0..points.len().saturating_sub(1) {
            let len = distance(points[index], points[index + 1]);
            let need = radius[index] + radius[index + 1];
            if need > len + EPS && need > EPS {
                let scale = if len <= EPS { 0.0 } else { len / need };
                radius[index] *= scale;
                radius[index + 1] *= scale;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    radius
}

fn push_line(segments: &mut Vec<Segment>, point: Point) {
    let (x, y) = match segments.last() {
        Some(Segment::Line { x, y } | Segment::Arc { x, y, .. }) => (*x, *y),
        None => {
            segments.push(Segment::Line {
                x: point.x,
                y: point.y,
            });
            return;
        }
    };
    if (x - point.x).abs() <= EPS && (y - point.y).abs() <= EPS {
        return;
    }
    segments.push(Segment::Line {
        x: point.x,
        y: point.y,
    });
}

fn direction(from: Point, to: Point) -> Point {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= EPS {
        Point { x: 0.0, y: 0.0 }
    } else {
        Point {
            x: dx / len,
            y: dy / len,
        }
    }
}

fn distance(from: Point, to: Point) -> f64 {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    (dx * dx + dy * dy).sqrt()
}

fn near(a: &Point, b: &Point) -> bool {
    (a.x - b.x).abs() <= EPS && (a.y - b.y).abs() <= EPS
}

use nodelinkviz::layout;
use nodelinkviz::layout_json;
use nodelinkviz::Direction;
use nodelinkviz::Edge;
use nodelinkviz::Error;
use nodelinkviz::Layout;
use nodelinkviz::Node;
use nodelinkviz::Options;
use nodelinkviz::Point;
use nodelinkviz::Segment;

const EPS: f64 = 1e-6;

fn node(id: &str, width: f64, height: f64) -> Node {
    Node {
        id: id.to_string(),
        width,
        height,
    }
}

fn edge(id: &str, source: &str, target: &str) -> Edge {
    Edge {
        id: id.to_string(),
        source: source.to_string(),
        target: target.to_string(),
    }
}

fn placed(nodes: Vec<Node>, edges: Vec<Edge>) -> Layout {
    layout(&nodes, &edges, &Options::default()).unwrap()
}

fn at<'a>(laid: &'a Layout, id: &str) -> &'a nodelinkviz::PlacedNode {
    laid.nodes.iter().find(|node| node.id == id).unwrap()
}

fn wire<'a>(laid: &'a Layout, id: &str) -> &'a nodelinkviz::PlacedEdge {
    laid.edges.iter().find(|wire| wire.id == id).unwrap()
}

enum Side {
    West,
    East,
}

/// Ports on one side are evenly spaced, and the middle of that group is the
/// middle of the card.
fn assert_ports_centered(laid: &Layout, id: &str, side: Side) {
    let card = at(laid, id);
    let x = match side {
        Side::West => card.x,
        Side::East => card.x + card.width,
    };
    let mut ys = Vec::new();
    for edge in &laid.edges {
        for segment in &edge.segments {
            let point = segment_point(segment);
            if near(point.x, x) && point.y >= card.y - EPS && point.y <= card.y + card.height + EPS
            {
                ys.push(point.y);
            }
        }
    }
    ys.sort_by(|left, right| left.partial_cmp(right).unwrap());
    ys.dedup_by(|left, right| (*left - *right).abs() < 0.05);
    assert!(!ys.is_empty(), "{id} has no arrow on this side");
    let group = (ys[0] + ys[ys.len() - 1]) / 2.0;
    let center = card.y + card.height / 2.0;
    assert!(
        near(group, center),
        "{id} arrows sit around {group}, the card is at {center}: {ys:?}"
    );
    if ys.len() > 1 {
        let gap = ys[1] - ys[0];
        for pair in ys.windows(2) {
            assert!(
                (pair[1] - pair[0] - gap).abs() < 0.05,
                "{id} arrows are not evenly spaced: {ys:?}"
            );
        }
    }
}

#[test]
fn separates_wires_that_share_a_side() {
    let laid = placed(
        vec![
            node("a", 80.0, 48.0),
            node("b", 80.0, 30.0),
            node("c", 80.0, 30.0),
            node("d", 80.0, 30.0),
        ],
        vec![
            edge("ab", "a", "b"),
            edge("ac", "a", "c"),
            edge("ad", "a", "d"),
        ],
    );
    let a = at(&laid, "a");
    let mut starts = vec![
        ("b", segment_point(&wire(&laid, "ab").segments[0]).y),
        ("c", segment_point(&wire(&laid, "ac").segments[0]).y),
        ("d", segment_point(&wire(&laid, "ad").segments[0]).y),
    ];
    for (id, y) in &starts {
        assert!(
            *y >= a.y + a.radius - EPS && *y <= a.y + a.height - a.radius + EPS,
            "{id} leaves on the corner curve"
        );
    }
    starts.sort_by(|left, right| left.1.partial_cmp(&right.1).unwrap());
    assert!(starts[0].1 + 4.0 < starts[1].1 && starts[1].1 + 4.0 < starts[2].1);
    let by_target: Vec<&str> = starts.iter().map(|(id, _)| *id).collect();
    let mut targets: Vec<&str> = by_target.clone();
    targets.sort_by(|&left, &right| at(&laid, left).y.partial_cmp(&at(&laid, right).y).unwrap());
    assert_eq!(by_target, targets);
    assert_eq!(line_crossings(&laid), 0);
    assert_clear_round_routes(&laid);
}

#[test]
fn places_a_straight_wire_on_the_centers() {
    let laid = placed(
        vec![node("a", 80.0, 40.0), node("b", 80.0, 40.0)],
        vec![edge("e", "a", "b")],
    );
    let a = at(&laid, "a");
    let b = at(&laid, "b");
    assert!((a.x - 0.0).abs() < EPS);
    assert!((b.x - 140.0).abs() < EPS);
    assert!((a.y - b.y).abs() < EPS);
    assert!(near(a.radius, 10.0));
    let segments = &wire(&laid, "e").segments;
    assert_eq!(segments.len(), 2);
    assert!(is_line_at(
        &segments[0],
        a.x + a.width,
        a.y + a.height / 2.0
    ));
    assert!(is_line_at(&segments[1], b.x, b.y + b.height / 2.0));
}

#[test]
fn stacks_unconnected_cards_with_the_node_gap() {
    let options = Options {
        node_gap: 36.0,
        ..Options::default()
    };
    let nodes = vec![
        node("a", 10.0, 10.0),
        node("b", 10.0, 18.0),
        node("c", 10.0, 12.0),
    ];
    let laid = layout(&nodes, &[], &options).unwrap();
    let a = at(&laid, "a");
    let b = at(&laid, "b");
    let c = at(&laid, "c");
    assert!(near(a.x, b.x) && near(b.x, c.x));
    assert!(near(b.y, a.y + a.height + 36.0));
    assert!(near(c.y, b.y + b.height + 36.0));
}

#[test]
fn puts_the_next_lane_one_lane_gap_over() {
    let options = Options {
        lane_gap: 60.0,
        ..Options::default()
    };
    let laid = layout(
        &[node("a", 80.0, 20.0), node("b", 30.0, 20.0)],
        &[edge("e", "a", "b")],
        &options,
    )
    .unwrap();
    assert!(near(at(&laid, "b").x, at(&laid, "a").x + 80.0 + 60.0));
}

#[test]
fn untangles_a_crossed_pair() {
    let laid = placed(
        vec![
            node("a", 40.0, 20.0),
            node("b", 40.0, 20.0),
            node("c", 40.0, 20.0),
            node("d", 40.0, 20.0),
        ],
        vec![edge("ad", "a", "d"), edge("bc", "b", "c")],
    );
    let a_above_b = at(&laid, "a").y < at(&laid, "b").y;
    let d_above_c = at(&laid, "d").y < at(&laid, "c").y;
    assert_eq!(a_above_b, d_above_c);
    assert!((at(&laid, "a").y - at(&laid, "b").y).abs() > 1.0);
    assert_clear_round_routes(&laid);
}

#[test]
fn ranks_a_join_after_both_branches() {
    let laid = placed(
        vec![
            node("a", 30.0, 20.0),
            node("b", 30.0, 20.0),
            node("c", 30.0, 24.0),
            node("d", 30.0, 20.0),
        ],
        vec![
            edge("ab", "a", "b"),
            edge("ac", "a", "c"),
            edge("bd", "b", "d"),
            edge("cd", "c", "d"),
        ],
    );
    let a = at(&laid, "a").x;
    let b = at(&laid, "b").x;
    let c = at(&laid, "c").x;
    let d = at(&laid, "d").x;
    assert!(a < b && a < c && b < d && c < d);
    assert!(near(b, c));
}

#[test]
fn keeps_a_skipped_lane_from_crossing_the_short_wires() {
    let options = Options {
        node_gap: 28.0,
        lane_gap: 108.0,
        edge_gap: 16.0,
        node_radius: 12.0,
        bend_radius: 16.0,
        sweeps: 6,
        ..Options::default()
    };
    let nodes = vec![
        node("component", 130.0, 48.0),
        node("decision", 110.0, 48.0),
        node("issue", 140.0, 48.0),
        node("convention", 140.0, 48.0),
        node("person", 100.0, 48.0),
        node("interface", 120.0, 48.0),
        node("keyfile", 110.0, 48.0),
    ];
    let edges = vec![
        edge("cd", "component", "decision"),
        edge("ci", "component", "issue"),
        edge("cc", "component", "convention"),
        edge("cp", "component", "person"),
        edge("cf", "component", "interface"),
        edge("ck", "component", "keyfile"),
        edge("dp", "decision", "person"),
        edge("fk", "interface", "keyfile"),
        edge("ic", "issue", "convention"),
    ];
    let laid = layout(&nodes, &edges, &options).unwrap();
    let component = at(&laid, "component");
    let mut starts = Vec::new();
    for edge in &laid.edges {
        let start = segment_point(&edge.segments[0]);
        if near(start.x, component.x + component.width) {
            starts.push(start.y);
        }
    }
    starts.sort_by(|left, right| left.partial_cmp(right).unwrap());
    starts.dedup_by(|left, right| (*left - *right).abs() < EPS);
    assert_eq!(starts.len(), 6, "component wires share a start: {starts:?}");
    let gap = starts[1] - starts[0];
    for pair in starts.windows(2) {
        assert!(
            (pair[1] - pair[0] - gap).abs() < 0.05,
            "outgoing arrows are not evenly spaced: {starts:?}"
        );
    }
    let component_mid = component.y + component.height / 2.0;
    let group_mid = (starts[0] + starts[starts.len() - 1]) / 2.0;
    assert!(
        near(group_mid, component_mid),
        "component exits sit around {group_mid}, the card is at {component_mid}"
    );
    let convention = at(&laid, "convention");
    let flat = convention.height - 2.0 * convention.radius;
    let mut convention_ys = Vec::new();
    for edge in &laid.edges {
        let end = segment_point(edge.segments.last().unwrap());
        if near(end.x, convention.x)
            && end.y >= convention.y - EPS
            && end.y <= convention.y + convention.height + EPS
        {
            convention_ys.push(end.y);
        }
    }
    convention_ys.sort_by(|left, right| left.partial_cmp(right).unwrap());
    convention_ys.dedup_by(|left, right| (*left - *right).abs() < 0.05);
    assert_eq!(convention_ys.len(), 2, "{convention_ys:?}");
    let convention_gap = convention_ys[1] - convention_ys[0];
    assert!(
        (convention_gap - options.edge_gap).abs() < 0.05,
        "convention arrows are {convention_gap} apart, the gutter gap is {}",
        options.edge_gap
    );
    assert!(
        convention_gap < flat - 1.0,
        "convention arrows still span the whole side: {convention_gap}"
    );
    for id in ["cd", "ic", "dp", "fk"] {
        let ys = segment_ys(wire(&laid, id));
        let straight = ys[0];
        assert!(
            ys.iter().all(|y| near(*y, straight)),
            "{id} bends away from {straight}: {ys:?}"
        );
    }
    for (id, side) in [
        ("convention", Side::West),
        ("person", Side::West),
        ("keyfile", Side::West),
        ("issue", Side::East),
        ("decision", Side::East),
        ("interface", Side::East),
    ] {
        assert_ports_centered(&laid, id, side);
    }
    assert_eq!(line_crossings(&laid), 0);
    assert_clear_round_routes(&laid);
    assert!(near(at(&laid, "person").width, 100.0));
    assert!(near(at(&laid, "decision").width, 110.0));
    let entry = at(&laid, "convention").x;
    for id in ["person", "keyfile"] {
        assert!(near(at(&laid, id).x, entry), "{id} entry drifts");
    }
    let exit_x = at(&laid, "issue").x + at(&laid, "issue").width;
    for id in ["cc", "cp", "ck", "ic", "dp", "fk"] {
        let segments = &wire(&laid, id).segments;
        assert!(near(segment_point(segments.last().unwrap()).x, entry));
        let mut previous = segment_point(&segments[0]);
        for segment in segments.iter().skip(1) {
            let point = segment_point(segment);
            if near(point.x, previous.x)
                && point.x > exit_x - 1.0
                && (point.y - previous.y).abs() > 1.0
            {
                assert!(
                    point.x > exit_x + 8.0,
                    "{id} turns on the card edge at {}",
                    point.x
                );
            }
            previous = point;
        }
    }
}

#[test]
fn keeps_a_long_wire_out_of_the_middle_card() {
    let laid = placed(
        vec![
            node("a", 40.0, 40.0),
            node("b", 50.0, 30.0),
            node("c", 40.0, 40.0),
        ],
        vec![
            edge("ab", "a", "b"),
            edge("bc", "b", "c"),
            edge("ac", "a", "c"),
        ],
    );
    assert!(at(&laid, "a").x < at(&laid, "b").x && at(&laid, "b").x < at(&laid, "c").x);
    assert_clear_round_routes(&laid);
}

#[test]
fn walks_a_cycle_around_the_cards() {
    let laid = placed(
        vec![
            node("a", 40.0, 24.0),
            node("b", 40.0, 24.0),
            node("c", 40.0, 24.0),
        ],
        vec![
            edge("ab", "a", "b"),
            edge("bc", "b", "c"),
            edge("ca", "c", "a"),
        ],
    );
    let back = wire(&laid, "ca");
    let card_top = laid
        .nodes
        .iter()
        .map(|node| node.y)
        .fold(f64::INFINITY, f64::min);
    let wire_top = segment_ys(back).into_iter().fold(f64::INFINITY, f64::min);
    assert!(wire_top < card_top - 1.0);
    assert_clear_round_routes(&laid);
}

#[test]
fn keeps_a_loop_under_the_card_and_a_long_wire_on_one_channel() {
    let options = Options {
        node_gap: 28.0,
        lane_gap: 108.0,
        edge_gap: 16.0,
        node_radius: 12.0,
        bend_radius: 16.0,
        sweeps: 6,
        ..Options::default()
    };
    let nodes = vec![
        node("tick", 90.0, 48.0),
        node("replace", 120.0, 48.0),
        node("start", 100.0, 48.0),
        node("healthy", 130.0, 48.0),
        node("defer", 110.0, 64.0),
    ];
    let edges = vec![
        edge("15s", "tick", "replace"),
        edge("loop", "tick", "tick"),
        edge("2s", "replace", "start"),
        edge("matches", "replace", "healthy"),
        edge("inside", "start", "healthy"),
        edge("28s", "start", "defer"),
        edge("next", "healthy", "tick"),
        edge("occupied", "tick", "defer"),
    ];
    let laid = layout(&nodes, &edges, &options).unwrap();
    let tick = at(&laid, "tick");
    for segment in &wire(&laid, "loop").segments {
        let point = segment_point(segment);
        assert!(
            point.x >= tick.x - EPS && point.x <= tick.x + tick.width + EPS,
            "the loop leaves the card's right side at {}",
            point.x
        );
    }
    assert_eq!(crosses(&laid, "loop", "15s"), 0);
    assert_eq!(crosses(&laid, "loop", "occupied"), 0);
    for id in ["15s", "2s", "28s"] {
        let straight = segment_ys(wire(&laid, id));
        assert!(
            straight.iter().all(|y| near(*y, straight[0])),
            "{id} bends: {straight:?}"
        );
    }
    let replace = at(&laid, "replace");
    let start = at(&laid, "start");
    let mut channel = Vec::new();
    let occupied = wire(&laid, "occupied");
    let mut previous = segment_point(&occupied.segments[0]);
    for segment in occupied.segments.iter().skip(1) {
        let point = segment_point(segment);
        let mid_x = (previous.x + point.x) / 2.0;
        let under_replace = mid_x > replace.x + EPS && mid_x < replace.x + replace.width - EPS;
        let under_start = mid_x > start.x + EPS && mid_x < start.x + start.width - EPS;
        if near(previous.y, point.y) && (under_replace || under_start) {
            channel.push(point.y);
        }
        previous = point;
    }
    assert!(!channel.is_empty(), "Tick to Defer has no straight run");
    assert!(
        channel.iter().all(|y| near(*y, channel[0])),
        "Tick to Defer stair-steps: {channel:?}"
    );
    assert!(channel[0] > replace.y + replace.height);
    assert!(channel[0] > start.y + start.height);
    assert_clear_round_routes(&laid);
}

#[test]
fn returns_a_self_loop_to_the_card_border() {
    let laid = placed(vec![node("a", 50.0, 30.0)], vec![edge("loop", "a", "a")]);
    let card = at(&laid, "a");
    let segments = &wire(&laid, "loop").segments;
    assert!(segments.len() >= 3);
    assert!(on_border(card, &segment_point(&segments[0])));
    assert!(on_border(card, &segment_point(segments.last().unwrap())));
    assert!(segment_ys(wire(&laid, "loop")).iter().any(|_| true));
    assert!(segments.iter().any(|segment| match segment {
        Segment::Line { x, .. } | Segment::Arc { x, .. } => *x > card.x + card.width + 1.0,
    }));
    let corner = arc_around(
        segments,
        card.x + card.width - card.radius,
        card.y + card.height - card.radius,
    );
    assert!(near(corner, card.radius + 14.0));
    assert_clear_round_routes(&laid);
}

#[test]
fn clamps_a_round_rect_to_half_the_shorter_side() {
    let laid = placed(vec![node("a", 8.0, 20.0)], vec![]);
    assert!(near(at(&laid, "a").radius, 4.0));
}

#[test]
fn bends_a_bundle_around_one_center() {
    let options = Options {
        node_gap: 20.0,
        lane_gap: 160.0,
        edge_gap: 14.0,
        node_radius: 6.0,
        bend_radius: 12.0,
        // The barycenter order keeps s0 and s1 far from t, so their wires
        // have to turn as a bundle. A search would move them next to t.
        search: false,
        ..Options::default()
    };
    let nodes = vec![
        node("s0", 40.0, 30.0),
        node("s1", 40.0, 30.0),
        node("s2", 40.0, 30.0),
        node("s3", 40.0, 30.0),
        node("s4", 40.0, 30.0),
        node("s5", 40.0, 30.0),
        node("t", 40.0, 30.0),
    ];
    let edges = vec![edge("a", "s0", "t"), edge("b", "s1", "t")];
    let laid = layout(&nodes, &edges, &options).unwrap();
    let source = at(&laid, "s0");
    assert!(near(source.width, 40.0));
    assert!(near(at(&laid, "s1").x, source.x));
    let exit_x = source.x + source.width + options.bend_radius;
    for id in ["a", "b"] {
        let segments = &wire(&laid, id).segments;
        assert!(near(
            segment_point(segments.last().unwrap()).x,
            at(&laid, "t").x
        ));
        let turned = segments.windows(2).any(|pair| {
            let start = segment_point(&pair[0]);
            let end = segment_point(&pair[1]);
            near(start.x, exit_x) && near(end.x, exit_x) && (start.y - end.y).abs() > 1.0
        });
        assert!(turned, "{id} does not turn clear of the card");
        let round = segments.iter().any(|segment| match segment {
            Segment::Arc { radius, .. } => *radius > 8.0,
            Segment::Line { .. } => false,
        });
        assert!(round, "{id} lost its quarter circle");
    }
    assert_clear_round_routes(&laid);
}

#[test]
fn stacks_loops_on_the_card_corner() {
    let laid = placed(
        vec![node("a", 80.0, 48.0)],
        vec![edge("inner", "a", "a"), edge("outer", "a", "a")],
    );
    let card = at(&laid, "a");
    let cx = card.x + card.width - card.radius;
    let cy = card.y + card.height - card.radius;
    let inner = arc_around(&wire(&laid, "inner").segments, cx, cy);
    let outer = arc_around(&wire(&laid, "outer").segments, cx, cy);
    assert!(outer > inner + 10.0);
    assert_clear_round_routes(&laid);
}

#[test]
fn shares_the_gutter_center_of_two_backward_wires() {
    let laid = placed(
        vec![
            node("a", 40.0, 28.0),
            node("b", 40.0, 28.0),
            node("c", 40.0, 28.0),
        ],
        vec![
            edge("ab", "a", "b"),
            edge("ba", "b", "a"),
            edge("ac", "a", "c"),
            edge("ca", "c", "a"),
        ],
    );
    let back_b = arc_centers(&wire(&laid, "ba").segments);
    let back_c = arc_centers(&wire(&laid, "ca").segments);
    let shared = back_b.iter().any(|(bx, by, _)| {
        back_c
            .iter()
            .any(|(cx, cy, _)| near(*bx, *cx) && near(*by, *cy))
    });
    assert!(shared);
    assert_clear_round_routes(&laid);
}

#[test]
fn routes_a_return_around_the_quieter_margin() {
    let options = Options {
        node_gap: 28.0,
        lane_gap: 108.0,
        edge_gap: 16.0,
        node_radius: 12.0,
        bend_radius: 16.0,
        sweeps: 6,
        ..Options::default()
    };
    let nodes = vec![
        node("expect", 150.0, 48.0),
        node("running", 160.0, 48.0),
        node("rerun", 180.0, 48.0),
        node("diagnose", 120.0, 48.0),
        node("green", 90.0, 48.0),
        node("restart", 160.0, 48.0),
        node("hold", 140.0, 48.0),
        node("end", 70.0, 48.0),
    ];
    let edges = vec![
        edge("appear", "expect", "running"),
        edge("grace", "expect", "restart"),
        edge("pass", "running", "green"),
        edge("stall", "running", "restart"),
        edge("flake", "running", "rerun"),
        edge("confirmed", "rerun", "running"),
        edge("other", "running", "diagnose"),
        edge("replaced", "restart", "expect"),
        edge("stuck", "restart", "hold"),
        edge("pushed", "diagnose", "expect"),
        edge("person", "diagnose", "hold"),
        edge("done", "green", "end"),
    ];
    let laid = layout(&nodes, &edges, &options).unwrap();
    let expect = at(&laid, "expect");
    let restart = at(&laid, "restart");
    let diagnose = at(&laid, "diagnose");
    assert!(
        segment_ys(wire(&laid, "replaced"))
            .iter()
            .any(|y| *y > restart.y + restart.height + 1.0),
        "restart returns through the wires above it"
    );
    assert!(
        segment_ys(wire(&laid, "pushed"))
            .iter()
            .any(|y| *y < diagnose.y - 1.0),
        "diagnose returns through the wires below it"
    );
    let pushed_in = segment_point(wire(&laid, "pushed").segments.last().unwrap());
    let replaced_in = segment_point(wire(&laid, "replaced").segments.last().unwrap());
    assert!(near(pushed_in.x, expect.x) && near(replaced_in.x, expect.x));
    assert!(
        pushed_in.y < replaced_in.y,
        "the upper return enters below the lower one"
    );
    assert_eq!(crosses(&laid, "replaced", "pushed"), 0);
    assert_eq!(crosses(&laid, "replaced", "person"), 0);
    assert_clear_round_routes(&laid);
}

/// Three stages under one root, each with its own groups, each group with
/// its own leaves. The shape of a failure-mode tree.
fn tree() -> (Vec<Node>, Vec<Edge>) {
    let mut nodes = vec![node("root", 140.0, 52.0)];
    let mut edges = Vec::new();
    for (stage, groups) in [("s1", 4), ("s2", 6), ("s3", 3)] {
        nodes.push(node(stage, 220.0, 46.0));
        edges.push(edge(&format!("root-{stage}"), "root", stage));
        for group in 0..groups {
            let group_id = format!("{stage}g{group}");
            nodes.push(node(&group_id, 150.0 + 20.0 * (group % 3) as f64, 38.0));
            edges.push(edge(&format!("{stage}-{group_id}"), stage, &group_id));
            for leaf in 0..(2 + group % 4) {
                let leaf_id = format!("{group_id}l{leaf}");
                nodes.push(node(&leaf_id, 180.0, 30.0));
                edges.push(edge(&format!("{group_id}-{leaf_id}"), &group_id, &leaf_id));
            }
        }
    }
    (nodes, edges)
}

fn tree_options() -> Options {
    Options {
        node_gap: 10.0,
        lane_gap: 84.0,
        edge_gap: 10.0,
        node_radius: 9.0,
        bend_radius: 10.0,
        sweeps: 6,
        ..Options::default()
    }
}

#[test]
fn fans_a_tree_out_from_its_middle_child() {
    let (nodes, edges) = tree();
    let laid = layout(&nodes, &edges, &tree_options()).unwrap();
    assert_eq!(line_crossings(&laid), 0);
    // Each stage sits level with one of its middle groups, so that wire is
    // straight, and the stages keep their order down the page.
    for (stage, middle) in [
        ("s1", ["s1g1", "s1g2"]),
        ("s2", ["s2g2", "s2g3"]),
        ("s3", ["s3g1", "s3g1"]),
    ] {
        let straight = middle.iter().any(|group| {
            let ys = segment_ys(wire(&laid, &format!("{stage}-{group}")));
            ys.iter().all(|y| near(*y, ys[0]))
        });
        assert!(straight, "{stage} has no straight wire to a middle group");
    }
    assert!(at(&laid, "s1").y + at(&laid, "s1").height < at(&laid, "s2").y);
    assert!(at(&laid, "s2").y + at(&laid, "s2").height < at(&laid, "s3").y);
    assert_clear_round_routes(&laid);
}

#[test]
fn turns_the_lanes_into_rows() {
    let (nodes, edges) = tree();
    let sideways: Vec<Node> = nodes
        .iter()
        .map(|card| node(&card.id, card.height, card.width))
        .collect();
    let columns = layout(&sideways, &edges, &tree_options()).unwrap();
    let rows = layout(
        &nodes,
        &edges,
        &Options {
            direction: Direction::TopBottom,
            ..tree_options()
        },
    )
    .unwrap();
    assert!(near(rows.width, columns.height));
    assert!(near(rows.height, columns.width));
    for (row, column) in rows.nodes.iter().zip(&columns.nodes) {
        assert!(near(row.x, column.y) && near(row.y, column.x), "{}", row.id);
        assert!(near(row.width, column.height) && near(row.height, column.width));
    }
    // The root is on top, every arrow leaves a bottom side and enters a top side.
    let root = at(&rows, "root");
    assert!(rows.nodes.iter().all(|card| card.y >= root.y - EPS));
    for wire in &rows.edges {
        let [source, target] = [0, 1].map(|end| {
            let id = &edges.iter().find(|edge| edge.id == wire.id).unwrap();
            at(&rows, if end == 0 { &id.source } else { &id.target })
        });
        let first = segment_point(&wire.segments[0]);
        let last = segment_point(wire.segments.last().unwrap());
        assert!(near(first.y, source.y + source.height), "{} start", wire.id);
        assert!(near(last.y, target.y), "{} end", wire.id);
    }
    assert_eq!(line_crossings(&rows), 0);
    assert_clear_round_routes(&rows);
}

#[test]
fn flips_for_right_to_left_and_bottom_to_top() {
    let (nodes, edges) = tree();
    for direction in [Direction::RightLeft, Direction::BottomTop] {
        let laid = layout(
            &nodes,
            &edges,
            &Options {
                direction,
                ..tree_options()
            },
        )
        .unwrap();
        let root = at(&laid, "root");
        let leaf = at(&laid, "s1g0l0");
        match direction {
            Direction::RightLeft => assert!(root.x > leaf.x + leaf.width),
            _ => assert!(root.y > leaf.y + leaf.height),
        }
        assert_eq!(line_crossings(&laid), 0);
        assert_clear_round_routes(&laid);
    }
}

#[test]
fn reads_the_direction_from_json() {
    let spec = |direction: &str| {
        format!(
            r#"{{"nodes":[{{"id":"a","width":80,"height":30}},{{"id":"b","width":80,"height":30}}],
            "edges":[{{"id":"ab","source":"a","target":"b"}}],"options":{{"direction":"{direction}"}}}}"#
        )
    };
    let read = |direction: &str| -> serde_json::Value {
        serde_json::from_str(&layout_json(&spec(direction)).unwrap()).unwrap()
    };
    let across = read("LR");
    assert!(across["nodes"][1]["x"].as_f64().unwrap() > 80.0);
    for name in ["TB", "UD"] {
        let down = read(name);
        assert!(near(down["nodes"][1]["x"].as_f64().unwrap(), 0.0));
        assert!(down["nodes"][1]["y"].as_f64().unwrap() > 30.0);
    }
    assert!(layout_json(&spec("sideways")).is_err());
}

#[test]
fn rejects_a_duplicate_node() {
    let err = layout(
        &[node("a", 10.0, 10.0), node("a", 12.0, 12.0)],
        &[],
        &Options::default(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::DuplicateNode(id) if id == "a"));
}

#[test]
fn rejects_an_unknown_endpoint() {
    let err = layout(
        &[node("a", 10.0, 10.0)],
        &[edge("e", "a", "missing")],
        &Options::default(),
    )
    .unwrap_err();
    assert!(
        matches!(err, Error::UnknownEndpoint { edge, node } if edge == "e" && node == "missing")
    );
}

#[test]
fn rejects_a_negative_size() {
    let err = layout(&[node("a", -1.0, 10.0)], &[], &Options::default()).unwrap_err();
    assert!(matches!(err, Error::InvalidSize { node } if node == "a"));
}

#[test]
fn repeats_a_diagram_for_the_same_input() {
    let nodes = vec![
        node("a", 20.0, 20.0),
        node("b", 30.0, 16.0),
        node("c", 18.0, 28.0),
    ];
    let edges = vec![
        edge("ab", "a", "b"),
        edge("ba", "b", "a"),
        edge("ac", "a", "c"),
    ];
    let options = Options::default();
    assert_eq!(
        layout(&nodes, &edges, &options).unwrap(),
        layout(&nodes, &edges, &options).unwrap()
    );
}

#[test]
fn keeps_random_diagrams_orthogonal_and_clear() {
    let mut state = 0x5eed_u64;
    for _ in 0..24 {
        let count = 3 + (mix(&mut state) % 5) as usize;
        let nodes: Vec<Node> = (0..count)
            .map(|index| {
                let width = 24.0 + (mix(&mut state) % 40) as f64;
                let height = 16.0 + (mix(&mut state) % 30) as f64;
                node(&format!("n{index}"), width, height)
            })
            .collect();
        let mut edges = Vec::new();
        for source in 0..count {
            for target in 0..count {
                if mix(&mut state).is_multiple_of(4) {
                    let id = format!("e{}-{}", edges.len(), mix(&mut state) % 997);
                    edges.push(edge(&id, &nodes[source].id, &nodes[target].id));
                }
            }
        }
        let laid = layout(&nodes, &edges, &Options::default()).unwrap();
        assert_eq!(laid.nodes.len(), count);
        assert_eq!(laid.edges.len(), edges.len());
        assert_clear_round_routes(&laid);
        assert!(laid.width.is_finite() && laid.height.is_finite());
    }
}

fn mix(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn near(left: f64, right: f64) -> bool {
    (left - right).abs() < EPS
}

fn assert_clear_round_routes(laid: &Layout) {
    for left in &laid.nodes {
        for right in &laid.nodes {
            if left.id == right.id {
                continue;
            }
            let separated = left.x + left.width <= right.x + EPS
                || right.x + right.width <= left.x + EPS
                || left.y + left.height <= right.y + EPS
                || right.y + right.height <= left.y + EPS;
            assert!(separated, "{} overlaps {}", left.id, right.id);
        }
        assert!(left.radius <= left.width.min(left.height) / 2.0 + EPS);
    }
    for wire in &laid.edges {
        assert!(wire.segments.len() >= 2, "{}", wire.id);
        let mut cursor = None;
        for segment in &wire.segments {
            match *segment {
                Segment::Line { x, y } => {
                    if let Some((px, py)) = cursor {
                        assert!(
                            near(px, x) || near(py, y),
                            "{} has a diagonal segment",
                            wire.id
                        );
                        sample_clear(laid, &wire.id, px, py, x, y, None);
                    }
                    cursor = Some((x, y));
                }
                Segment::Arc {
                    x,
                    y,
                    cx,
                    cy,
                    radius,
                    clockwise,
                } => {
                    let (px, py) = cursor.expect("an arc needs a start");
                    let in_x = px - cx;
                    let in_y = py - cy;
                    let out_x = x - cx;
                    let out_y = y - cy;
                    assert!(near((in_x * in_x + in_y * in_y).sqrt(), radius));
                    assert!(near((out_x * out_x + out_y * out_y).sqrt(), radius));
                    assert!(
                        (in_x * out_x + in_y * out_y).abs() < radius * radius * 0.08,
                        "{} arc is not a quarter turn",
                        wire.id
                    );
                    sample_clear(laid, &wire.id, px, py, x, y, Some((cx, cy, clockwise)));
                    cursor = Some((x, y));
                }
            }
        }
    }
}

fn sample_clear(
    laid: &Layout,
    id: &str,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    arc: Option<(f64, f64, bool)>,
) {
    for step in 0..=8 {
        let t = step as f64 / 8.0;
        let (x, y) = if let Some((cx, cy, clockwise)) = arc {
            let a0 = (y0 - cy).atan2(x0 - cx);
            let mut sweep = (y1 - cy).atan2(x1 - cx) - a0;
            if clockwise && sweep < 0.0 {
                sweep += std::f64::consts::TAU;
            } else if !clockwise && sweep > 0.0 {
                sweep -= std::f64::consts::TAU;
            }
            let angle = a0 + sweep * t;
            (
                cx + (x0 - cx).hypot(y0 - cy) * angle.cos(),
                cy + (x0 - cx).hypot(y0 - cy) * angle.sin(),
            )
        } else {
            (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)
        };
        for card in &laid.nodes {
            assert!(
                !inside(card, x, y),
                "{id} passes through {} at ({x}, {y})",
                card.id
            );
        }
    }
}

fn inside(card: &nodelinkviz::PlacedNode, x: f64, y: f64) -> bool {
    x > card.x + EPS
        && x < card.x + card.width - EPS
        && y > card.y + EPS
        && y < card.y + card.height - EPS
}

fn arc_around(segments: &[Segment], cx: f64, cy: f64) -> f64 {
    for segment in segments {
        if let Segment::Arc {
            cx: arc_x,
            cy: arc_y,
            radius,
            ..
        } = segment
        {
            if near(*arc_x, cx) && near(*arc_y, cy) {
                return *radius;
            }
        }
    }
    panic!("no arc around ({cx}, {cy})");
}

fn arc_centers(segments: &[Segment]) -> Vec<(f64, f64, f64)> {
    segments
        .iter()
        .filter_map(|segment| match segment {
            Segment::Arc { cx, cy, radius, .. } => Some((*cx, *cy, *radius)),
            Segment::Line { .. } => None,
        })
        .collect()
}

fn segment_point(segment: &Segment) -> Point {
    match segment {
        Segment::Line { x, y } | Segment::Arc { x, y, .. } => Point { x: *x, y: *y },
    }
}

fn segment_ys(edge: &nodelinkviz::PlacedEdge) -> Vec<f64> {
    edge.segments
        .iter()
        .map(|segment| match segment {
            Segment::Line { y, .. } | Segment::Arc { y, .. } => *y,
        })
        .collect()
}

fn crosses(laid: &Layout, left_id: &str, right_id: &str) -> usize {
    let mut count = 0;
    for (a, b) in edge_lines(wire(laid, left_id)) {
        for (c, d) in edge_lines(wire(laid, right_id)) {
            if proper_cross(a, b, c, d) {
                count += 1;
            }
        }
    }
    count
}

fn edge_lines(edge: &nodelinkviz::PlacedEdge) -> Vec<(Point, Point)> {
    let mut lines = Vec::new();
    let mut previous = None;
    for segment in &edge.segments {
        let point = segment_point(segment);
        if let (Some(start), Segment::Line { .. }) = (previous, segment) {
            lines.push((start, point));
        }
        previous = Some(point);
    }
    lines
}

fn line_crossings(laid: &Layout) -> usize {
    let mut lines = Vec::new();
    for wire in &laid.edges {
        let mut previous = None;
        for segment in &wire.segments {
            let point = segment_point(segment);
            if let (Some(start), Segment::Line { .. }) = (previous, segment) {
                lines.push((start, point));
            }
            previous = Some(point);
        }
    }
    let mut count = 0;
    for (index, (a, b)) in lines.iter().enumerate() {
        for (c, d) in &lines[index + 1..] {
            if proper_cross(*a, *b, *c, *d) {
                count += 1;
            }
        }
    }
    count
}

fn proper_cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    fn orient(p: Point, q: Point, r: Point) -> f64 {
        (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x)
    }
    let one = orient(a, b, c);
    let two = orient(a, b, d);
    let three = orient(c, d, a);
    let four = orient(c, d, b);
    one * two < -EPS && three * four < -EPS
}

fn is_line_at(segment: &Segment, x: f64, y: f64) -> bool {
    match segment {
        Segment::Line { x: sx, y: sy } => near(*sx, x) && near(*sy, y),
        Segment::Arc { .. } => false,
    }
}

fn on_border(card: &nodelinkviz::PlacedNode, point: &Point) -> bool {
    let on_x = near(point.x, card.x) || near(point.x, card.x + card.width);
    let on_y = near(point.y, card.y) || near(point.y, card.y + card.height);
    let within_x = point.x >= card.x - EPS && point.x <= card.x + card.width + EPS;
    let within_y = point.y >= card.y - EPS && point.y <= card.y + card.height + EPS;
    within_x && within_y && (on_x || on_y)
}

/// Two cards in the middle row each point at both cards in the row below, so
/// one crossing there cannot be avoided. A wire from the top skips the middle
/// row. Passing between the two middle cards crosses a second time; the
/// search finds a plan with only the one crossing.
#[test]
fn searches_for_the_arrangement_with_the_fewest_crossings() {
    let nodes = vec![
        node("main", 245.0, 60.0),
        node("config", 220.0, 60.0),
        node("monitor", 260.0, 60.0),
        node("check", 172.0, 60.0),
        node("notify", 215.0, 60.0),
        node("targets", 193.0, 60.0),
        node("webhook", 185.0, 60.0),
    ];
    let edges = vec![
        edge("main-config", "main", "config"),
        edge("main-monitor", "main", "monitor"),
        edge("main-notify", "main", "notify"),
        edge("config-check", "config", "check"),
        edge("config-notify", "config", "notify"),
        edge("monitor-check", "monitor", "check"),
        edge("monitor-notify", "monitor", "notify"),
        edge("check-targets", "check", "targets"),
        edge("notify-webhook", "notify", "webhook"),
    ];
    let options = Options {
        direction: Direction::TopBottom,
        ..Options::default()
    };
    let searched = layout(&nodes, &edges, &options).unwrap();
    let kept = layout(
        &nodes,
        &edges,
        &Options {
            search: false,
            ..options.clone()
        },
    )
    .unwrap();
    assert_eq!(wire_crossings(&kept), 2);
    assert_eq!(wire_crossings(&searched), 1);
    assert_clear_round_routes(&searched);
    assert_eq!(layout(&nodes, &edges, &options).unwrap(), searched);
}

/// Crossings between wires, with each arc cut into short chords. A wire that
/// runs through another wire's bend counts: the bend point lies inside a piece
/// of the other wire, and the bending wire's neighbors sit on both sides.
fn wire_crossings(laid: &Layout) -> usize {
    let wires: Vec<Vec<Point>> = laid.edges.iter().map(sampled).collect();
    let mut count = 0;
    for (index, left) in wires.iter().enumerate() {
        for right in &wires[index + 1..] {
            for a in left.windows(2) {
                for c in right.windows(2) {
                    if proper_cross(a[0], a[1], c[0], c[1]) {
                        count += 1;
                    }
                }
            }
            for (one, other) in [(left, right), (right, left)] {
                for bend in one.windows(3) {
                    let through = other.windows(2).any(|piece| {
                        lies_inside(bend[1], piece[0], piece[1])
                            && side(piece[0], piece[1], bend[0]) * side(piece[0], piece[1], bend[2])
                                < -1e-6
                    });
                    if through {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

fn sampled(edge: &nodelinkviz::PlacedEdge) -> Vec<Point> {
    let mut points: Vec<Point> = Vec::new();
    for segment in &edge.segments {
        match *segment {
            Segment::Line { x, y } => points.push(Point { x, y }),
            Segment::Arc {
                x,
                y,
                cx,
                cy,
                radius,
                clockwise,
            } => {
                let start = *points.last().expect("an arc needs a start");
                let from = (start.y - cy).atan2(start.x - cx);
                let mut sweep = (y - cy).atan2(x - cx) - from;
                if clockwise && sweep < 0.0 {
                    sweep += std::f64::consts::TAU;
                } else if !clockwise && sweep > 0.0 {
                    sweep -= std::f64::consts::TAU;
                }
                for step in 1..8 {
                    let angle = from + sweep * step as f64 / 8.0;
                    points.push(Point {
                        x: cx + radius * angle.cos(),
                        y: cy + radius * angle.sin(),
                    });
                }
                points.push(Point { x, y });
            }
        }
    }
    points
}

fn side(a: Point, b: Point, p: Point) -> f64 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

fn lies_inside(p: Point, a: Point, b: Point) -> bool {
    let length = (b.x - a.x).hypot(b.y - a.y);
    if length < 1e-9 || side(a, b, p).abs() > 1e-6 * length.max(1.0) {
        return false;
    }
    let along = ((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / length;
    along > 1e-6 && along < length - 1e-6
}

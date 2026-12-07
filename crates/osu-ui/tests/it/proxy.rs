//! `ProxyDrawable` (`proxy.rs`): the original is painted where its proxy stands, not where it is; the proxy is never present; the
//! original is painted only while it is drawn itself; the cached and the reference walk agree.

use crate::common;

use osu_ui::*;

fn boxed(tree: &mut Tree, parent: NodeId, x: f32) -> NodeId {
    let b = tree.add(parent, Kind::Box);
    tree.set_size(b, v2(10.0, 10.0));
    tree.set_position(b, v2(x, 0.0));
    b
}

/// The x of each quad the cached walk draws, in order.
fn xs(tree: &Tree) -> Vec<f32> {
    let mut rec = common::Recorder::default();
    Emitter::new().emit_cached_to(tree, &mut rec);
    rec.0
        .iter()
        .map(|c| {
            let at = c.find("tl: [").expect("a quad has tl") + 5;
            c[at..].split(',').next().expect("x").parse::<f32>().expect("number")
        })
        .collect()
}

#[test]
fn the_original_is_painted_at_its_proxy() {
    let mut tree = Tree::new();
    let root = tree.root();
    let a = boxed(&mut tree, root, 0.0);
    let _b = boxed(&mut tree, root, 20.0);
    let _c = boxed(&mut tree, root, 40.0);
    tree.update();
    assert_eq!(xs(&tree), vec![0.0, 20.0, 40.0]);
    let proxy = tree.create_proxy(root, a);
    tree.update();
    assert_eq!(xs(&tree), vec![20.0, 40.0, 0.0], "the proxied box is painted last, where its proxy is");
    assert!(!tree.node(proxy).is_present(), "a proxy is never present");
    common::assert_caches_and_emit(&tree, "proxied");
    let mut lines = Vec::new();
    osu_ui::dump::dump(&tree, root, &mut lines);
    assert!(lines.iter().any(|l| l.contains("\"type\":\"ProxyDrawable\"") && l.contains("\"present\":false")), "{lines:?}");
}

#[test]
fn the_original_is_painted_only_while_it_is_drawn() {
    let mut tree = Tree::new();
    let root = tree.root();
    let layer = tree.add(root, Kind::Container);
    let a = boxed(&mut tree, layer, 0.0);
    let proxy_layer = tree.add(root, Kind::Container);
    tree.create_proxy(proxy_layer, a);
    tree.update();
    assert_eq!(xs(&tree), vec![0.0]);
    // an ancestor that is not present draws nothing, and its proxy neither
    tree.set_alpha(layer, 0.0);
    tree.update();
    assert!(xs(&tree).is_empty());
    common::assert_caches_and_emit(&tree, "ancestor hidden");
    tree.set_alpha(layer, 1.0);
    tree.update();
    assert_eq!(xs(&tree), vec![0.0]);
    tree.set_alpha(a, 0.0);
    tree.update();
    assert!(xs(&tree).is_empty());
    common::assert_caches_and_emit(&tree, "original hidden");
}

#[test]
fn a_proxy_of_a_container_draws_its_subtree_with_the_original_matrices() {
    let mut tree = Tree::new();
    let root = tree.root();
    let layer = tree.add(root, Kind::Container);
    tree.set_position(layer, v2(100.0, 0.0));
    let inner = tree.add(layer, Kind::Container);
    boxed(&mut tree, inner, 5.0);
    let top = tree.add(root, Kind::Container);
    let p = tree.create_proxy(top, inner);
    // a proxy of a proxy's container (lazer: `aboveHitObjectsContent` holds the proxy of the judgement text)
    let outer = tree.add(root, Kind::Container);
    tree.create_proxy(outer, top);
    tree.update();
    assert_eq!(tree.node(p).proxy_of, Some(inner));
    assert_eq!(xs(&tree), vec![105.0], "drawn once, through the proxy of the container that holds the first proxy");
    common::assert_caches_and_emit(&tree, "container proxy");
}

#[test]
fn a_removed_proxy_returns_the_original_to_its_place() {
    let mut tree = Tree::new();
    let root = tree.root();
    let a = boxed(&mut tree, root, 0.0);
    let _b = boxed(&mut tree, root, 20.0);
    tree.create_proxy(root, a);
    tree.update();
    assert_eq!(xs(&tree), vec![20.0, 0.0]);
    assert!(tree.remove_proxy(a));
    assert!(!tree.has_proxy(a));
    assert!(!tree.remove_proxy(a), "it had no proxy any more");
    tree.update();
    assert_eq!(xs(&tree), vec![0.0, 20.0], "the original is painted where it stands again");
    common::assert_caches_and_emit(&tree, "unproxied");
    tree.create_proxy(root, a);
    tree.update();
    assert_eq!(xs(&tree), vec![20.0, 0.0], "CreateProxy may be called anew");
}

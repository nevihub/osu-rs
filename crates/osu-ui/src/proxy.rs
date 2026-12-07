//! osu-framework's `ProxyDrawable` (`Drawable.CreateProxy`): a drawable that draws another drawable's subtree where the proxy
//! stands in the draw order, so a drawable can be painted in a layer above or below its siblings while it stays where it is in
//! the tree (lazer uses it for the approach circles and spinners of `OsuPlayfield` and the judgement text above the hit objects).
//!
//! framework: osu.Framework/Graphics/Drawable.ProxyDrawable.cs, Drawable.cs (`CreateProxy`, `HasProxy`),
//! Containers/CompositeDrawable.cs (`addFromComposite`: a drawable that has a proxy adds no draw node to its parent; the proxy's
//! draw node draws the original's). The original keeps its place, its update and its layout; only where it is painted moves.
//!
//! What the original draws is what the framework draws for it: its own draw node and its subtree, with its own matrices and colour,
//! but none of its ancestors' masking. It is drawn only in a frame in which it is itself drawn (it and every ancestor alive and
//! present), as the framework draws a proxy only when the original's draw node was generated that frame.
//!
//! A proxy is never present (`ProxyDrawable.IsPresent` is false), so the oracle's `--only-present` dump leaves it out and so does
//! `dump`; the emitters look for it by `Node::proxy_of`. The owner of the original removes the proxy when it removes the original
//! (lazer's `ProxyContainer` keeps a proxy as long as its original's lifetime allows).

use crate::node::*;
use crate::tree::Tree;

impl Tree {
    /// `original.CreateProxy()` added to `parent` (`ProxyContainer.Add`). An original has one proxy at most.
    pub fn create_proxy(&mut self, parent: NodeId, original: NodeId) -> NodeId {
        let proxy = self.add(parent, Kind::Container);
        self.link_proxy(proxy, original);
        proxy
    }

    /// Makes `proxy` (a node added where the proxy stands in the draw order, for an original that is created after it) the proxy of
    /// `original`: `CreateProxy` for a caller that has to place the proxy before the original exists.
    pub fn link_proxy(&mut self, proxy: NodeId, original: NodeId) {
        assert!(!self.nodes[original.0 as usize].proxied, "CreateProxy was already called on this drawable");
        assert!(self.nodes[proxy.0 as usize].kind == Kind::Container && self.nodes[proxy.0 as usize].children.is_empty(), "a proxy is an empty node");
        self.set_type_name(proxy, "ProxyDrawable");
        self.nodes[proxy.0 as usize].proxy_of = Some(original);
        self.nodes[original.0 as usize].proxied = true;
        self.sync_cflags(proxy);
        self.sync_cflags(original);
        self.sync_present(proxy);
    }

    /// Disposes the proxy of `original` (`ProxyDrawable.Dispose`: the proxy leaves its parent and the original has no proxy any more, so
    /// it is drawn where it stands again and `CreateProxy` may be called anew). Returns whether it had one.
    pub fn remove_proxy(&mut self, original: NodeId) -> bool {
        let found = (0..self.nodes.len()).find(|&i| self.nodes[i].proxy_of == Some(original) && self.nodes[i].parent.is_some());
        let Some(i) = found else { return false };
        let proxy = NodeId(i as _);
        self.remove(proxy);
        self.nodes[original.0 as usize].proxied = false;
        self.sync_cflags(original);
        true
    }

    /// `Drawable.HasProxy`
    pub fn has_proxy(&self, id: NodeId) -> bool {
        self.nodes[id.0 as usize].proxied
    }

    /// Whether the original of a proxy is drawn this frame: it and every ancestor alive and present.
    pub(crate) fn proxy_original_drawn(&self, original: NodeId) -> bool {
        let mut cur = original;
        loop {
            let n = &self.nodes[cur.0 as usize];
            if !n.is_present() {
                return false;
            }
            match n.parent {
                Some(p) => {
                    if !n.is_alive {
                        return false;
                    }
                    cur = p;
                }
                None => return cur == NodeId(0),
            }
        }
    }
}

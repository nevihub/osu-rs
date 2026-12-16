//! Image page packing: the skyline packer and the page choice for pictures added with `Renderer::add_image`
//! (split from renderer.rs to keep it under the file-size budget).

use super::*;
use std::collections::VecDeque;

/// The next power of two at least `n` (1 for 0).
pub(super) fn pow2ceil(n: u32) -> u32 {
    n.next_power_of_two()
}

/// Texture sides for a page holding `used` texels: the next powers of two, at least [`PAGE_MIN`] a side.
pub(super) fn model_dims(used: [u32; 2]) -> [u32; 2] {
    [pow2ceil(used[0]).max(PAGE_MIN), pow2ceil(used[1]).max(PAGE_MIN)]
}

/// Skyline packing state of one image page: segments `(x, y, width)` covering `[0, limit[0])`, sorted
/// by x and merged where neighbours share a y. A picture lands on the skyline at a segment's left edge,
/// on top of the tallest segment it spans. Freed pictures' room stays spent until the page is dropped
/// (its last picture freed), as with the shelf packing this replaced.
#[derive(Clone)]
pub(super) struct Packer {
    /// Packing bound per side (powers of two, bumped by the pictures placed on the page).
    pub(super) limit: [u32; 2],
    pub(super) nodes: Vec<[u32; 3]>,
    /// Texels used: the right and bottom edges of everything placed.
    pub(super) used: [u32; 2],
    /// `model_dims(used)`: the texture size the page choice charges for. A presized page's real texture
    /// is made at its final size, but the model still grows as pictures land, so the choices made while
    /// placing match the simulation that planned the page.
    pub(super) model_tex: [u32; 2],
}

impl Packer {
    pub(super) fn new(limit: [u32; 2]) -> Self {
        Self { limit, nodes: vec![[0, 0, limit[0]]], used: [0, 0], model_tex: [PAGE_MIN, PAGE_MIN] }
    }

    pub(super) fn model_bytes(&self) -> u64 {
        u64::from(self.model_tex[0]) * u64::from(self.model_tex[1]) * 4
    }

    pub(super) fn model_bytes_for(used: [u32; 2]) -> u64 {
        let m = model_dims(used);
        u64::from(m[0]) * u64::from(m[1]) * 4
    }

    /// The spot for a `w` x `h` picture that grows the page's texture the least (then sits lowest,
    /// then leftmost), or `None` when it fits nowhere on the skyline within the limit.
    pub(super) fn spot(&self, w: u32, h: u32) -> Option<(u32, u32)> {
        let mut best: Option<(u64, u32, u32)> = None;
        let mut best_xy = (0, 0);
        for (i, node) in self.nodes.iter().enumerate() {
            let x = node[0];
            if x + w > self.limit[0] {
                continue;
            }
            let (mut y, mut covered, mut j) = (node[1], x, i);
            while covered < x + w && j < self.nodes.len() {
                y = y.max(self.nodes[j][1]);
                covered += self.nodes[j][2];
                j += 1;
            }
            if y + h > self.limit[1] {
                continue;
            }
            let cand = (Self::model_bytes_for([self.used[0].max(x + w), self.used[1].max(y + h)]), y + h, x);
            if best.is_none_or(|b| cand < b) {
                best = Some(cand);
                best_xy = (x, y);
            }
        }
        best.map(|_| best_xy)
    }

    /// Reserves the texels at `(x, y)` named by [`Packer::spot`].
    pub(super) fn place(&mut self, x: u32, y: u32, w: u32, h: u32) {
        let mut nodes: Vec<[u32; 3]> = Vec::with_capacity(self.nodes.len() + 2);
        let mut inserted = false;
        for seg in &self.nodes {
            let (sx, sy, sw) = (seg[0], seg[1], seg[2]);
            if sx + sw <= x {
                nodes.push(*seg);
            } else if sx >= x + w {
                if !inserted {
                    nodes.push([x, y + h, w]);
                    inserted = true;
                }
                nodes.push(*seg);
            } else {
                if sx < x {
                    nodes.push([sx, sy, x - sx]);
                }
                if !inserted {
                    nodes.push([x, y + h, w]);
                    inserted = true;
                }
                if sx + sw > x + w {
                    nodes.push([x + w, sy, sx + sw - (x + w)]);
                }
            }
        }
        if !inserted {
            nodes.push([x, y + h, w]);
        }
        let mut merged: Vec<[u32; 3]> = Vec::with_capacity(nodes.len());
        for nd in nodes {
            match merged.last_mut() {
                Some(last) if last[1] == nd[1] && last[0] + last[2] == nd[0] => last[2] += nd[2],
                _ => merged.push(nd),
            }
        }
        self.nodes = merged;
        self.used = [self.used[0].max(x + w), self.used[1].max(y + h)];
        self.model_tex = model_dims(self.used);
    }
}

/// A page a picture can go on, for [`decide_placement`]: a real page or a simulated packer.
pub(super) trait PackHost {
    fn pack(&self) -> &Packer;
}

impl PackHost for Packer {
    fn pack(&self) -> &Packer {
        self
    }
}

impl PackHost for ImagePage {
    fn pack(&self) -> &Packer {
        &self.pack
    }
}

/// Where a `pw` x `ph` picture goes: the existing page whose texture grows the least by taking it
/// (then the lowest, then the earliest page), unless a fresh page's own texture costs less than
/// that growth divided by `factor`.
pub(super) enum Placement {
    Existing(usize, u32, u32),
    New,
}

pub(super) fn decide_placement<H: PackHost>(pages: &[Option<H>], pw: u32, ph: u32, factor: u64) -> Placement {
    let mut best: Option<(u64, u32, usize)> = None;
    let (mut best_i, mut best_xy) = (0, (0, 0));
    for (i, page) in pages.iter().enumerate() {
        let Some(page) = page else { continue };
        let Some((x, y)) = page.pack().spot(pw, ph) else { continue };
        let p = page.pack();
        let used = [p.used[0].max(x + pw), p.used[1].max(y + ph)];
        let cand = (Packer::model_bytes_for(used) - p.model_bytes(), y + ph, i);
        if best.is_none_or(|b| cand < b) {
            best = Some(cand);
            best_i = i;
            best_xy = (x, y);
        }
    }
    match best {
        Some((delta, _, _)) if !(Packer::model_bytes_for([pw, ph]) * factor < delta) => Placement::Existing(best_i, best_xy.0, best_xy.1),
        _ => Placement::New,
    }
}

/// A page limit of at least `base` a side and at least the next powers of two of the picture, at most `max_page`.
pub(super) fn bump_limit(base: [u32; 2], pw: u32, ph: u32, max_page: u32) -> [u32; 2] {
    [base[0].max(pow2ceil(pw)).min(max_page).max(pw), base[1].max(pow2ceil(ph)).min(max_page).max(ph)]
}

/// The plan [`Renderer::presize_image_pages`] made for a known batch: each new page's limit and final
/// texture size, in the order the batch's simulation created them.
pub(super) struct PagePlan {
    pub(super) templates: VecDeque<([u32; 2], [u32; 2])>,
    pub(super) factor: u64,
    pub(super) base_limit: [u32; 2],
}

impl Renderer {
    /// Plans the image pages for a batch the caller is about to upload with `add_image`/`reserve_image`,
    /// in the order given in `sizes` (picture sizes in pixels, borders added here): simulates the
    /// placement for several page limits and new-page factors, keeps the plan with the fewest texture
    /// bytes (among those within a sixteenth of the fewest, the fewest pages), and stores each new
    /// page's limit and final texture size. Uploading the batch then makes every page once, whole, at
    /// its final size: no growth copies, and no 4096x4096 page for a batch that needs a quarter of it.
    /// Pictures uploaded in another order, or after the planned ones run out, simply place by the
    /// usual rules (a planned page may then grow, or a plain page be made); end the batch with
    /// `set_full_image_pages(false)`.
    pub fn presize_image_pages(&mut self, sizes: &[(u32, u32)]) {
        let pics: Vec<[u32; 2]> = sizes
            .iter()
            .filter_map(|&(w, h)| {
                let (pw, ph) = (w + 2, h + 2);
                (w > 0 && h > 0 && pw <= self.max_page && ph <= self.max_page).then_some([pw, ph])
            })
            .collect();
        if pics.is_empty() {
            return;
        }
        let snapshot: Vec<Option<Packer>> = self.image_pages.iter().map(|p| p.as_ref().map(|page| page.pack.clone())).collect();
        let max_page = self.max_page;
        let simulate = |base: [u32; 2], factor: u64| {
            let mut pages = snapshot.clone();
            let mut created: Vec<usize> = Vec::new();
            for [pw, ph] in &pics {
                match decide_placement(&pages, *pw, *ph, factor) {
                    Placement::Existing(i, x, y) => {
                        pages[i].as_mut().expect("existing page").place(x, y, *pw, *ph);
                    }
                    Placement::New => {
                        let mut pack = Packer::new(bump_limit(base, *pw, *ph, max_page));
                        let (x, y) = pack.spot(*pw, *ph).expect("a picture fits a fresh page");
                        pack.place(x, y, *pw, *ph);
                        created.push(pages.len());
                        pages.push(Some(pack));
                    }
                }
            }
            let total: u64 = pages.iter().flatten().map(|p| p.model_bytes()).sum();
            (total, created, pages)
        };
        let mut results: Vec<(u64, usize, [u32; 2], u64)> = Vec::new();
        for lw in [1024, 2048, 4096] {
            for lh in [1024, 2048, 4096] {
                for factor in [1, 2, 4] {
                    let (total, created, _) = simulate([lw, lh], factor);
                    results.push((total, created.len(), [lw, lh], factor));
                }
            }
        }
        let min_total = results.iter().map(|r| r.0).min().unwrap_or(0);
        let &(_, _, base, factor) = results
            .iter()
            .filter(|r| r.0 * 16 <= min_total * 17)
            .min_by_key(|r| (r.1, r.0))
            .expect("there are candidates");
        let (_, created, pages) = simulate(base, factor);
        let templates = created
            .iter()
            .map(|&i| {
                let p = pages[i].as_ref().expect("created page");
                (p.limit, p.model_tex)
            })
            .collect();
        self.page_plan = Some(PagePlan { templates, factor, base_limit: base });
    }

    /// The limit and first texture size of a new page for a `pw` x `ph` picture: the next planned
    /// page when a batch plan is running, a whole limit page in full mode, else a page starting at
    /// the picture's own power-of-two size and growing with its pictures.
    pub(super) fn new_page_for(&mut self, pw: u32, ph: u32) -> usize {
        let (limit, tex) = if let Some(plan) = self.page_plan.as_mut() {
            match plan.templates.pop_front() {
                Some((lim, tex)) => {
                    let limit = bump_limit(lim, pw, ph, self.max_page);
                    let tex = [tex[0].max(pow2ceil(pw)).max(PAGE_MIN).min(limit[0]), tex[1].max(pow2ceil(ph)).max(PAGE_MIN).min(limit[1])];
                    (limit, tex)
                }
                None => {
                    let limit = bump_limit(plan.base_limit, pw, ph, self.max_page);
                    let tex = model_dims([pw, ph]);
                    (limit, [tex[0].min(limit[0]), tex[1].min(limit[1])])
                }
            }
        } else if self.image_pages_full {
            let limit = bump_limit([PAGE_LIMIT, PAGE_LIMIT], pw, ph, self.max_page);
            (limit, limit)
        } else {
            let limit = bump_limit([PAGE_LIMIT, PAGE_LIMIT], pw, ph, self.max_page);
            let tex = model_dims([pw, ph]);
            (limit, [tex[0].min(limit[0]), tex[1].min(limit[1])])
        };
        self.new_image_page(limit, tex)
    }
}

use crate::font::FontRegistry;
use crate::scene::{Layer, LayerKind};
use crate::text::{layout_text, TextLayout};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayMode {
    #[default]
    Block,
    FlexRow,
    FlexCol,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PositionMode {
    #[default]
    Relative,
    Absolute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anchor {
    #[default]
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Anchor {
    pub fn factors(self) -> (f32, f32) {
        match self {
            Anchor::TopLeft => (0.0, 0.0),
            Anchor::TopCenter => (0.5, 0.0),
            Anchor::TopRight => (1.0, 0.0),
            Anchor::CenterLeft => (0.0, 0.5),
            Anchor::Center => (0.5, 0.5),
            Anchor::CenterRight => (1.0, 0.5),
            Anchor::BottomLeft => (0.0, 1.0),
            Anchor::BottomCenter => (0.5, 1.0),
            Anchor::BottomRight => (1.0, 1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Dim {
    #[default]
    Auto,
    Px(f32),
    Pct(f32),
}

impl Dim {
    pub fn resolve(self, parent: f32) -> Option<f32> {
        match self {
            Dim::Auto => None,
            Dim::Px(v) => Some(v),
            Dim::Pct(p) => Some(parent * (p / 100.0)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackSize {
    Px(f32),
    Fr(f32),
    Pct(f32),
    Auto,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LayoutStyle {
    pub display: DisplayMode,
    pub position: PositionMode,
    pub anchor: Anchor,
    pub x: f32,
    pub y: f32,
    pub width: Dim,
    pub height: Dim,
    pub min_w: Option<f32>,
    pub max_w: Option<f32>,
    pub min_h: Option<f32>,
    pub max_h: Option<f32>,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_wrap: bool,
    pub justify: Justify,
    pub align_items: Align,
    pub align_self: Option<Align>,
    pub gap: [f32; 2],
    /// `[top, right, bottom, left]`
    pub padding: [f32; 4],
    /// `[top, right, bottom, left]`
    pub margin: [f32; 4],
    pub grid_cols: Vec<TrackSize>,
    pub grid_rows: Vec<TrackSize>,
    pub col_span: usize,
    pub row_span: usize,
}

impl Default for LayoutStyle {
    fn default() -> Self {
        Self {
            display: DisplayMode::Block,
            position: PositionMode::Relative,
            anchor: Anchor::TopLeft,
            x: 0.0,
            y: 0.0,
            width: Dim::Auto,
            height: Dim::Auto,
            min_w: None,
            max_w: None,
            min_h: None,
            max_h: None,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_wrap: false,
            justify: Justify::Start,
            align_items: Align::Stretch,
            align_self: None,
            gap: [0.0, 0.0],
            padding: [0.0; 4],
            margin: [0.0; 4],
            grid_cols: Vec::new(),
            grid_rows: Vec::new(),
            col_span: 1,
            row_span: 1,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LayoutBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text_layout: Option<TextLayout>,
    pub children: Vec<LayoutBox>,
}

/// Computes full Flexbox, CSS Grid, and Anchor-constraint layout for the entire layer tree.
pub fn compute_layout(root: &Layer, canvas_w: f32, canvas_h: f32, fonts: &FontRegistry) -> LayoutBox {
    layout_node(root, 0.0, 0.0, Some(canvas_w), Some(canvas_h), canvas_w, canvas_h, fonts)
}

#[allow(clippy::too_many_arguments)]
fn measure_intrinsic(
    node: &Layer,
    avail_w: f32,
    avail_h: f32,
    fonts: &FontRegistry,
) -> (f32, f32) {
    let st = &node.layout;
    let pad_x = st.padding[1] + st.padding[3];
    let pad_y = st.padding[0] + st.padding[2];

    let mut w = st.width.resolve(avail_w);
    let mut h = st.height.resolve(avail_h);

    if let (Some(ww), Some(hh)) = (w, h) {
        return (clamp_dim(ww, st.min_w, st.max_w), clamp_dim(hh, st.min_h, st.max_h));
    }

    match &node.kind {
        LayerKind::Text { content, style } => {
            let max_text_w = w
                .map(|ww| (ww - pad_x).max(1.0))
                .or_else(|| st.max_w.map(|mw| (mw - pad_x).max(1.0)))
                .or_else(|| {
                    if avail_w > 1.0 {
                        Some((avail_w - pad_x).max(1.0))
                    } else {
                        None
                    }
                });
            let tl = layout_text(fonts, content, style, max_text_w, h.map(|hh| (hh - pad_y).max(1.0)));
            let iw = w.unwrap_or(tl.width + pad_x);
            let ih = h.unwrap_or(tl.height + pad_y);
            return (
                clamp_dim(iw, st.min_w, st.max_w),
                clamp_dim(ih, st.min_h, st.max_h),
            );
        }
        LayerKind::Markdown { content, style } => {
            let max_md_w = w
                .map(|ww| (ww - pad_x).max(16.0))
                .or_else(|| st.max_w.map(|mw| (mw - pad_x).max(16.0)))
                .or_else(|| {
                    if avail_w > 16.0 {
                        Some((avail_w - pad_x).max(16.0))
                    } else {
                        None
                    }
                });
            let ml = crate::markdown::layout_markdown(fonts, content, style, max_md_w);
            let iw = w.unwrap_or(ml.width + pad_x);
            let ih = h.unwrap_or(ml.height + pad_y);
            return (
                clamp_dim(iw, st.min_w, st.max_w),
                clamp_dim(ih, st.min_h, st.max_h),
            );
        }
        _ => {
            let flow_children: Vec<&Layer> = node
                .children
                .iter()
                .filter(|c| c.visible && !c.is_mask && c.layout.position == PositionMode::Relative)
                .collect();

            if flow_children.is_empty() {
                let iw = w.unwrap_or(pad_x);
                let ih = h.unwrap_or(pad_y);
                return (
                    clamp_dim(iw, st.min_w, st.max_w),
                    clamp_dim(ih, st.min_h, st.max_h),
                );
            }

            let inner_avail_w = (w.unwrap_or(avail_w) - pad_x).max(0.0);
            let inner_avail_h = (h.unwrap_or(avail_h) - pad_y).max(0.0);

            match st.display {
                DisplayMode::FlexRow => {
                    let mut sum_w = 0.0f32;
                    let mut max_h = 0.0f32;
                    for (i, ch) in flow_children.iter().enumerate() {
                        let (cw, chh) = measure_intrinsic(ch, inner_avail_w, inner_avail_h, fonts);
                        sum_w += cw + ch.layout.margin[1] + ch.layout.margin[3];
                        if i > 0 {
                            sum_w += st.gap[0];
                        }
                        max_h = max_h.max(chh + ch.layout.margin[0] + ch.layout.margin[2]);
                    }
                    w = Some(w.unwrap_or(sum_w + pad_x));
                    h = Some(h.unwrap_or(max_h + pad_y));
                }
                DisplayMode::FlexCol | DisplayMode::Block => {
                    let mut max_w = 0.0f32;
                    let mut sum_h = 0.0f32;
                    for (i, ch) in flow_children.iter().enumerate() {
                        let (cw, chh) = measure_intrinsic(ch, inner_avail_w, inner_avail_h, fonts);
                        max_w = max_w.max(cw + ch.layout.margin[1] + ch.layout.margin[3]);
                        sum_h += chh + ch.layout.margin[0] + ch.layout.margin[2];
                        if i > 0 {
                            sum_h += st.gap[1];
                        }
                    }
                    w = Some(w.unwrap_or(max_w + pad_x));
                    h = Some(h.unwrap_or(sum_h + pad_y));
                }
                DisplayMode::Grid => {
                    let cols = st.grid_cols.len().max(1);
                    let col_widths = resolve_tracks(&st.grid_cols, inner_avail_w, st.gap[0], cols);
                    let mut row_heights: Vec<f32> = Vec::new();
                    let mut col_idx = 0usize;
                    let mut row_idx = 0usize;
                    for ch in &flow_children {
                        let span = ch.layout.col_span.max(1).min(cols);
                        if col_idx + span > cols {
                            col_idx = 0;
                            row_idx += 1;
                        }
                        let cell_w: f32 = (col_idx..col_idx + span)
                            .map(|c| col_widths.get(c).copied().unwrap_or(0.0))
                            .sum::<f32>()
                            + st.gap[0] * (span - 1) as f32;
                        let (_, chh) = measure_intrinsic(ch, cell_w, inner_avail_h, fonts);
                        if row_heights.len() <= row_idx {
                            row_heights.resize(row_idx + 1, 0.0);
                        }
                        row_heights[row_idx] = row_heights[row_idx]
                            .max(chh + ch.layout.margin[0] + ch.layout.margin[2]);
                        col_idx += span;
                    }
                    let total_w = col_widths.iter().sum::<f32>()
                        + st.gap[0] * cols.saturating_sub(1) as f32
                        + pad_x;
                    let total_h = row_heights.iter().sum::<f32>()
                        + st.gap[1] * row_heights.len().saturating_sub(1) as f32
                        + pad_y;
                    w = Some(w.unwrap_or(total_w));
                    h = Some(h.unwrap_or(total_h));
                }
            }
        }
    }

    (
        clamp_dim(w.unwrap_or(0.0), st.min_w, st.max_w),
        clamp_dim(h.unwrap_or(0.0), st.min_h, st.max_h),
    )
}

#[allow(clippy::too_many_arguments)]
fn layout_node(
    node: &Layer,
    origin_x: f32,
    origin_y: f32,
    forced_w: Option<f32>,
    forced_h: Option<f32>,
    parent_w: f32,
    parent_h: f32,
    fonts: &FontRegistry,
) -> LayoutBox {
    let st = &node.layout;
    let pad_top = st.padding[0];
    let pad_right = st.padding[1];
    let pad_bot = st.padding[2];
    let pad_left = st.padding[3];
    let pad_x = pad_left + pad_right;
    let pad_y = pad_top + pad_bot;

    let (intr_w, intr_h) = if forced_w.is_none() || forced_h.is_none() {
        measure_intrinsic(node, parent_w, parent_h, fonts)
    } else {
        (0.0, 0.0)
    };

    let w = clamp_dim(
        forced_w
            .or_else(|| st.width.resolve(parent_w))
            .unwrap_or(intr_w),
        st.min_w,
        st.max_w,
    );
    let h = clamp_dim(
        forced_h
            .or_else(|| st.height.resolve(parent_h))
            .unwrap_or(intr_h),
        st.min_h,
        st.max_h,
    );

    let content_x = origin_x + pad_left;
    let content_y = origin_y + pad_top;
    let content_w = (w - pad_x).max(0.0);
    let content_h = (h - pad_y).max(0.0);

    // Shape text if Text layer
    let text_layout = match &node.kind {
        LayerKind::Text { content, style } => {
            // Give auto-sized text a tiny +1.5px subpixel rounding cushion so measured single-line labels never spuriously wrap
            let wrap_w = if content_w > 1.0 {
                if st.width == Dim::Auto {
                    Some(content_w + 1.5)
                } else {
                    Some(content_w)
                }
            } else {
                None
            };
            Some(layout_text(
                fonts,
                content,
                style,
                wrap_w,
                if st.height != Dim::Auto || st.max_h.is_some() {
                    Some(content_h)
                } else {
                    None
                },
            ))
        }
        _ => None,
    };

    // Separate flow children vs absolute children, keeping original indices so children Vec stays 1:1
    let mut child_boxes: Vec<Option<LayoutBox>> = vec![None; node.children.len()];
    let flow_indices: Vec<usize> = node
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| c.visible && !c.is_mask && c.layout.position == PositionMode::Relative)
        .map(|(i, _)| i)
        .collect();

    if !flow_indices.is_empty() {
        match st.display {
            DisplayMode::FlexRow => {
                layout_flex(
                    node,
                    &flow_indices,
                    true,
                    content_x,
                    content_y,
                    content_w,
                    content_h,
                    fonts,
                    &mut child_boxes,
                );
            }
            DisplayMode::FlexCol => {
                layout_flex(
                    node,
                    &flow_indices,
                    false,
                    content_x,
                    content_y,
                    content_w,
                    content_h,
                    fonts,
                    &mut child_boxes,
                );
            }
            DisplayMode::Grid => {
                layout_grid(
                    node,
                    &flow_indices,
                    content_x,
                    content_y,
                    content_w,
                    content_h,
                    fonts,
                    &mut child_boxes,
                );
            }
            DisplayMode::Block => {
                let mut cur_y = content_y;
                for &idx in &flow_indices {
                    let ch = &node.children[idx];
                    let cst = &ch.layout;
                    let (mw, mh) = measure_intrinsic(ch, content_w, content_h, fonts);
                    let cw = cst.width.resolve(content_w).unwrap_or(mw);
                    let chh = cst.height.resolve(content_h).unwrap_or(mh);
                    let cx = content_x + cst.margin[3] + cst.x;
                    let cy = cur_y + cst.margin[0] + cst.y;
                    let b = layout_node(ch, cx, cy, Some(cw), Some(chh), content_w, content_h, fonts);
                    cur_y += b.h + cst.margin[0] + cst.margin[2] + st.gap[1];
                    child_boxes[idx] = Some(b);
                }
            }
        }
    }

    // Position absolute & mask children via anchor constraints
    for (idx, ch) in node.children.iter().enumerate() {
        if child_boxes[idx].is_some() {
            continue;
        }
        if !ch.visible {
            child_boxes[idx] = Some(LayoutBox {
                x: origin_x,
                y: origin_y,
                w: 0.0,
                h: 0.0,
                text_layout: None,
                children: Vec::new(),
            });
            continue;
        }
        let cst = &ch.layout;
        let (mw, mh) = measure_intrinsic(ch, w, h, fonts);
        let cw = clamp_dim(
            cst.width.resolve(w).unwrap_or(mw),
            cst.min_w,
            cst.max_w,
        );
        let chh = clamp_dim(
            cst.height.resolve(h).unwrap_or(mh),
            cst.min_h,
            cst.max_h,
        );
        let (ax, ay) = cst.anchor.factors();
        // Anchor maps both parent anchor point and child's own pivot point (e.g. bottom-right aligns bottom-right to bottom-right!)
        let cx = origin_x + w * ax - cw * ax + cst.x;
        let cy = origin_y + h * ay - chh * ay + cst.y;
        let b = layout_node(ch, cx, cy, Some(cw), Some(chh), w, h, fonts);
        child_boxes[idx] = Some(b);
    }

    LayoutBox {
        x: origin_x,
        y: origin_y,
        w,
        h,
        text_layout,
        children: child_boxes
            .into_iter()
            .map(|b| {
                b.unwrap_or(LayoutBox {
                    x: origin_x,
                    y: origin_y,
                    w: 0.0,
                    h: 0.0,
                    text_layout: None,
                    children: Vec::new(),
                })
            })
            .collect(),
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_flex(
    parent: &Layer,
    indices: &[usize],
    is_row: bool,
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
    fonts: &FontRegistry,
    out: &mut [Option<LayoutBox>],
) {
    let st = &parent.layout;
    let main_avail = if is_row { cw } else { ch };
    let cross_avail = if is_row { ch } else { cw };
    let main_gap = if is_row { st.gap[0] } else { st.gap[1] };
    let cross_gap = if is_row { st.gap[1] } else { st.gap[0] };

    // Measure base sizes for each flow child
    struct FlexItem {
        idx: usize,
        base_main: f32,
        base_cross: f32,
        margin_main_start: f32,
        margin_main_end: f32,
        margin_cross_start: f32,
        margin_cross_end: f32,
        grow: f32,
        shrink: f32,
        align: Align,
        cross_auto: bool,
    }

    let mut items: Vec<FlexItem> = Vec::with_capacity(indices.len());
    for &idx in indices {
        let child = &parent.children[idx];
        let cst = &child.layout;
        let (mw, mh) = measure_intrinsic(child, cw, ch, fonts);
        let (base_main, base_cross, mms, mme, mcs, mce, cross_auto) = if is_row {
            (
                cst.width.resolve(cw).unwrap_or(mw),
                cst.height.resolve(ch).unwrap_or(mh),
                cst.margin[3],
                cst.margin[1],
                cst.margin[0],
                cst.margin[2],
                cst.height == Dim::Auto,
            )
        } else {
            (
                cst.height.resolve(ch).unwrap_or(mh),
                cst.width.resolve(cw).unwrap_or(mw),
                cst.margin[0],
                cst.margin[2],
                cst.margin[3],
                cst.margin[1],
                cst.width == Dim::Auto,
            )
        };
        items.push(FlexItem {
            idx,
            base_main,
            base_cross,
            margin_main_start: mms,
            margin_main_end: mme,
            margin_cross_start: mcs,
            margin_cross_end: mce,
            grow: cst.flex_grow.max(0.0),
            shrink: cst.flex_shrink.max(0.0),
            align: cst.align_self.unwrap_or(st.align_items),
            cross_auto,
        });
    }

    // Partition into flex lines (single line unless flex_wrap = true)
    let mut lines: Vec<Vec<usize>> = Vec::new();
    if st.flex_wrap && main_avail > 0.0 {
        let mut cur_line: Vec<usize> = Vec::new();
        let mut line_main = 0.0f32;
        for (ii, item) in items.iter().enumerate() {
            let item_outer = item.base_main + item.margin_main_start + item.margin_main_end;
            let add_gap = if cur_line.is_empty() { 0.0 } else { main_gap };
            if !cur_line.is_empty() && line_main + add_gap + item_outer > main_avail + 0.5 {
                lines.push(std::mem::take(&mut cur_line));
                line_main = 0.0;
            }
            if !cur_line.is_empty() {
                line_main += main_gap;
            }
            line_main += item_outer;
            cur_line.push(ii);
        }
        if !cur_line.is_empty() {
            lines.push(cur_line);
        }
    } else {
        lines.push((0..items.len()).collect());
    }

    let line_count = lines.len();
    let mut cross_cursor = 0.0f32;

    for line in lines {
        let n = line.len();
        let total_gaps = main_gap * n.saturating_sub(1) as f32;
        let used_main: f32 = line
            .iter()
            .map(|&ii| {
                items[ii].base_main + items[ii].margin_main_start + items[ii].margin_main_end
            })
            .sum::<f32>()
            + total_gaps;

        let free = main_avail - used_main;
        let mut resolved_main: Vec<f32> = line.iter().map(|&ii| items[ii].base_main).collect();

        if free > 0.0 {
            let total_grow: f32 = line.iter().map(|&ii| items[ii].grow).sum();
            if total_grow > 0.0 {
                for (li, &ii) in line.iter().enumerate() {
                    if items[ii].grow > 0.0 {
                        resolved_main[li] += free * (items[ii].grow / total_grow);
                    }
                }
            }
        } else if free < 0.0 {
            let total_shrink_weight: f32 = line
                .iter()
                .map(|&ii| items[ii].shrink * items[ii].base_main.max(1.0))
                .sum();
            if total_shrink_weight > 0.0 {
                for (li, &ii) in line.iter().enumerate() {
                    let share =
                        (items[ii].shrink * items[ii].base_main.max(1.0)) / total_shrink_weight;
                    resolved_main[li] = (resolved_main[li] + free * share).max(0.0);
                }
            }
        }

        // Recompute remaining free space after flex-grow/shrink for justify-content
        let final_used: f32 = resolved_main
            .iter()
            .zip(line.iter())
            .map(|(&m, &ii)| m + items[ii].margin_main_start + items[ii].margin_main_end)
            .sum::<f32>()
            + total_gaps;
        let rem = (main_avail - final_used).max(0.0);

        let (mut main_cursor, extra_gap) = match st.justify {
            Justify::Start => (0.0, 0.0),
            Justify::Center => (rem * 0.5, 0.0),
            Justify::End => (rem, 0.0),
            Justify::SpaceBetween => {
                if n > 1 {
                    (0.0, rem / (n - 1) as f32)
                } else {
                    (0.0, 0.0)
                }
            }
            Justify::SpaceAround => {
                let step = rem / n as f32;
                (step * 0.5, step)
            }
            Justify::SpaceEvenly => {
                let step = rem / (n + 1) as f32;
                (step, step)
            }
        };

        // Determine cross size of this line
        let line_cross = if line_count == 1 && cross_avail > 0.0 {
            cross_avail
        } else {
            line.iter()
                .map(|&ii| {
                    items[ii].base_cross + items[ii].margin_cross_start + items[ii].margin_cross_end
                })
                .fold(0.0f32, f32::max)
        };

        for (li, &ii) in line.iter().enumerate() {
            let item = &items[ii];
            let child = &parent.children[item.idx];
            let m_size = resolved_main[li];

            let c_size = if item.align == Align::Stretch && item.cross_auto {
                (line_cross - item.margin_cross_start - item.margin_cross_end).max(0.0)
            } else {
                // If row item grew/shrank and is a Text node, re-measure wrapped height!
                if is_row && item.cross_auto && matches!(child.kind, LayerKind::Text { .. }) {
                    measure_intrinsic(child, m_size, line_cross, fonts).1
                } else {
                    item.base_cross
                }
            };

            let cross_offset = match item.align {
                Align::Start | Align::Stretch => item.margin_cross_start,
                Align::Center => {
                    item.margin_cross_start
                        + ((line_cross - c_size - item.margin_cross_start - item.margin_cross_end)
                            * 0.5)
                            .max(0.0)
                }
                Align::End => (line_cross - c_size - item.margin_cross_end).max(0.0),
            };

            main_cursor += item.margin_main_start;
            let (child_x, child_y, child_w, child_h) = if is_row {
                (
                    cx + main_cursor + child.layout.x,
                    cy + cross_cursor + cross_offset + child.layout.y,
                    m_size,
                    c_size,
                )
            } else {
                (
                    cx + cross_cursor + cross_offset + child.layout.x,
                    cy + main_cursor + child.layout.y,
                    c_size,
                    m_size,
                )
            };

            out[item.idx] = Some(layout_node(
                child,
                child_x,
                child_y,
                Some(child_w),
                Some(child_h),
                cw,
                ch,
                fonts,
            ));

            main_cursor += m_size + item.margin_main_end + main_gap + extra_gap;
        }
        cross_cursor += line_cross + cross_gap;
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_grid(
    parent: &Layer,
    indices: &[usize],
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
    fonts: &FontRegistry,
    out: &mut [Option<LayoutBox>],
) {
    let st = &parent.layout;
    let cols = st.grid_cols.len().max(1);
    let col_widths = resolve_tracks(&st.grid_cols, cw, st.gap[0], cols);

    // First pass: place items into grid cells and compute row heights
    struct Placement {
        idx: usize,
        col: usize,
        row: usize,
        row_span: usize,
        cell_w: f32,
        intr_h: f32,
    }

    let mut placements = Vec::with_capacity(indices.len());
    let mut cur_col = 0usize;
    let mut cur_row = 0usize;
    let mut row_count = 0usize;

    for &idx in indices {
        let child = &parent.children[idx];
        let cspan = child.layout.col_span.max(1).min(cols);
        let rspan = child.layout.row_span.max(1);
        if cur_col + cspan > cols {
            cur_col = 0;
            cur_row += 1;
        }
        let cell_w: f32 = (cur_col..cur_col + cspan)
            .map(|c| col_widths.get(c).copied().unwrap_or(0.0))
            .sum::<f32>()
            + st.gap[0] * (cspan - 1) as f32;
        let (_, ih) = measure_intrinsic(child, cell_w, ch, fonts);
        placements.push(Placement {
            idx,
            col: cur_col,
            row: cur_row,
            row_span: rspan,
            cell_w,
            intr_h: ih + child.layout.margin[0] + child.layout.margin[2],
        });
        row_count = row_count.max(cur_row + rspan);
        cur_col += cspan;
    }

    let mut row_heights = if !st.grid_rows.is_empty() {
        resolve_tracks(&st.grid_rows, ch, st.gap[1], row_count.max(st.grid_rows.len()))
    } else {
        vec![0.0f32; row_count]
    };
    if row_heights.len() < row_count {
        row_heights.resize(row_count, 0.0);
    }
    for p in &placements {
        if p.row_span == 1 && row_heights[p.row] < p.intr_h {
            row_heights[p.row] = p.intr_h;
        }
    }

    // Prefix offsets for columns and rows
    let mut col_x = Vec::with_capacity(cols);
    let mut acc_x = cx;
    for &w in &col_widths {
        col_x.push(acc_x);
        acc_x += w + st.gap[0];
    }
    let mut row_y = Vec::with_capacity(row_heights.len());
    let mut acc_y = cy;
    for &rh in &row_heights {
        row_y.push(acc_y);
        acc_y += rh + st.gap[1];
    }

    for p in placements {
        let child = &parent.children[p.idx];
        let cell_h: f32 = (p.row..p.row + p.row_span)
            .map(|r| row_heights.get(r).copied().unwrap_or(0.0))
            .sum::<f32>()
            + st.gap[1] * (p.row_span - 1) as f32;
        let x = col_x[p.col] + child.layout.margin[3] + child.layout.x;
        let y = row_y[p.row] + child.layout.margin[0] + child.layout.y;
        let w = (p.cell_w - child.layout.margin[1] - child.layout.margin[3]).max(0.0);
        let h = (cell_h - child.layout.margin[0] - child.layout.margin[2]).max(0.0);
        out[p.idx] = Some(layout_node(child, x, y, Some(w), Some(h), cw, ch, fonts));
    }
}

fn resolve_tracks(tracks: &[TrackSize], avail: f32, gap: f32, count: usize) -> Vec<f32> {
    let n = count.max(1);
    let gap_total = gap * n.saturating_sub(1) as f32;
    let usable = (avail - gap_total).max(0.0);

    let mut sizes = vec![0.0f32; n];
    let mut fixed_sum = 0.0f32;
    let mut total_fr = 0.0f32;

    for (i, slot) in sizes.iter_mut().enumerate() {
        let tr = tracks.get(i).copied().unwrap_or(TrackSize::Fr(1.0));
        match tr {
            TrackSize::Px(v) => {
                *slot = v;
                fixed_sum += v;
            }
            TrackSize::Pct(p) => {
                let v = usable * (p / 100.0);
                *slot = v;
                fixed_sum += v;
            }
            TrackSize::Fr(f) => {
                total_fr += f.max(0.0);
            }
            TrackSize::Auto => {
                total_fr += 1.0;
            }
        }
    }

    let rem = (usable - fixed_sum).max(0.0);
    if total_fr > 0.0 {
        for (i, slot) in sizes.iter_mut().enumerate() {
            let tr = tracks.get(i).copied().unwrap_or(TrackSize::Fr(1.0));
            match tr {
                TrackSize::Fr(f) => *slot = rem * (f.max(0.0) / total_fr),
                TrackSize::Auto => *slot = rem * (1.0 / total_fr),
                _ => {}
            }
        }
    }
    sizes
}

#[inline]
fn clamp_dim(val: f32, min_v: Option<f32>, max_v: Option<f32>) -> f32 {
    let mut v = val.max(0.0);
    if let Some(mn) = min_v {
        v = v.max(mn);
    }
    if let Some(mx) = max_v {
        v = v.min(mx);
    }
    v
}

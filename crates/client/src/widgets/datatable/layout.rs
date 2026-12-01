//! Responsive column-width allocation for [`crate::widgets::datatable`] tables.
//!
//! `gpui-component`'s `DataTable` sizes every column from a fixed pixel width
//! read out of `TableDelegate::column` on `TableState::refresh`. [`AutoColumns`]
//! bridges that to the panel's live width: [`super::table_render`] observes the
//! table container's resolved bounds during prepaint, distributes the available
//! width across each delegate's [`ColumnSpec`] list, and refreshes the table
//! only when the container width (or column count) actually changes — so manual
//! column drags and double-click `fit_col` remain intact until the panel itself
//! is resized.

use gpui_kit::{Pixels, component::table::TableDelegate, px};

/// Hard floor enforced by `gpui-component`'s `Column::default().min_width`.
const FLOOR_PX: f32 = 20.0;

/// Minimum width delta (px) before a container resize triggers a column
/// re-layout. Filters sub-pixel jitter while tracking panel/window resizes.
const RESIZE_EPSILON_PX: f32 = 1.0;

/// Responsive sizing rule for a single table column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnSpec {
    /// Minimum readable width (px). Also serves as the fallback width before
    /// the first layout pass measures the container, and as the floor below
    /// which horizontal scrolling takes over.
    pub min: f32,
    /// Relative share of spare width when the container is wider than the sum
    /// of `min` widths. `0.0` keeps the column pinned at `min` while weighted
    /// columns absorb the extra space (if every column has `weight == 0.0`,
    /// spare space is distributed proportionally to `min`).
    pub weight: f32,
}

impl ColumnSpec {
    /// Fixed-width column that stays at `width` while flexible columns absorb
    /// spare container width.
    pub const fn fixed(width: f32) -> Self {
        Self {
            min: width,
            weight: 0.0,
        }
    }

    /// Flexible column with minimum readable width `min` and relative growth
    /// `weight`.
    pub const fn flex(min: f32, weight: f32) -> Self {
        Self { min, weight }
    }
}

/// Per-delegate responsive column-width cache.
#[derive(Debug, Clone, Default)]
pub struct AutoColumns {
    last_width: Option<f32>,
    widths: Vec<f32>,
}

impl AutoColumns {
    /// Whether `available` usable pixels (or a changed column count) requires
    /// recomputing column widths. Cheap read-only check for `on_prepaint`.
    pub fn needs_sync(&self, available: f32, col_count: usize) -> bool {
        if available <= 0.0 || col_count == 0 {
            return false;
        }
        self.widths.len() != col_count
            || self
                .last_width
                .is_none_or(|prev| (prev - available).abs() >= RESIZE_EPSILON_PX)
    }

    /// Recompute widths for `available` usable pixels when the container width
    /// or column count changed. Returns `true` when the computed widths differ
    /// from the previously applied ones (so the caller should refresh the
    /// `TableState`).
    pub fn sync(&mut self, available: f32, specs: &[ColumnSpec]) -> bool {
        if !self.needs_sync(available, specs.len()) {
            return false;
        }
        self.last_width = Some(available);
        let next = distribute_widths(available, specs);
        if self.widths == next {
            return false;
        }
        self.widths = next;
        true
    }

    /// Re-apply the last measured container width to a newly replaced column
    /// spec list (used by dynamic-schema tables such as `StockScreenerDelegate`
    /// when a fresh export changes the header set).
    pub fn resync(&mut self, specs: &[ColumnSpec]) {
        self.widths.clear();
        if let Some(available) = self.last_width
            && available > 0.0
            && !specs.is_empty()
        {
            self.widths = distribute_widths(available, specs);
        }
    }

    /// Current width for column `col_ix`, falling back to `specs[col_ix].min`
    /// before the first layout pass.
    pub fn width_for(&self, col_ix: usize, specs: &[ColumnSpec]) -> Pixels {
        let fallback = specs.get(col_ix).map_or(100.0, |spec| spec.min);
        px(self.widths.get(col_ix).copied().unwrap_or(fallback))
    }
}

/// Table delegates that participate in automatic panel-width column sizing via
/// [`super::table_render`].
pub trait AutoWidthTable: TableDelegate {
    /// Read-only check used during prepaint to avoid scheduling redundant
    /// deferred refreshes on steady-state frames.
    fn needs_column_sync(&self, available: f32) -> bool;

    /// Update cached column widths for `available` usable pixels; returns
    /// `true` when `TableState::refresh` is needed.
    fn sync_column_widths(&mut self, available: f32) -> bool;
}

/// Distribute `available` usable pixels across `specs`.
///
/// - When `available <= sum(min)`: each column receives its `min` width (floored
///   at 20 px) and the table scrolls horizontally instead of crushing text.
/// - When `available > sum(min)`: the surplus is divided proportionally by
///   `weight` (or by `min` when all weights are zero), floored to whole pixels
///   with any rounding remainder given to the highest-weighted column so the
///   total matches `floor(available)` without causing a 1 px horizontal
///   overflow.
pub fn distribute_widths(available: f32, specs: &[ColumnSpec]) -> Vec<f32> {
    if specs.is_empty() {
        return Vec::new();
    }

    let target = available.floor().max(0.0);
    let mins: Vec<f32> = specs
        .iter()
        .map(|spec| spec.min.max(FLOOR_PX).floor())
        .collect();
    let min_sum: f32 = mins.iter().sum();

    if target <= min_sum {
        return mins;
    }

    let extra = target - min_sum;
    let weight_sum: f32 = specs.iter().map(|spec| spec.weight.max(0.0)).sum();

    let mut widths: Vec<f32> = if weight_sum > 0.0 {
        specs
            .iter()
            .zip(&mins)
            .map(|(spec, &min)| (min + extra * (spec.weight.max(0.0) / weight_sum)).floor())
            .collect()
    } else {
        mins.iter()
            .map(|&min| (min + extra * (min / min_sum)).floor())
            .collect()
    };

    let used: f32 = widths.iter().sum();
    let remainder = (target - used).max(0.0);
    if remainder >= 1.0 {
        let recipient = if weight_sum > 0.0 {
            specs
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.weight.total_cmp(&b.weight))
                .map(|(ix, _)| ix)
                .unwrap_or(0)
        } else {
            widths.len() - 1
        };
        widths[recipient] += remainder;
    }

    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_container_keeps_minimum_widths() {
        let specs = [
            ColumnSpec::flex(140.0, 1.0),
            ColumnSpec::fixed(88.0),
            ColumnSpec::fixed(92.0),
        ];
        assert_eq!(distribute_widths(250.0, &specs), vec![140.0, 88.0, 92.0]);
    }

    #[test]
    fn wide_container_gives_surplus_to_weighted_column() {
        let specs = [
            ColumnSpec::flex(140.0, 1.0),
            ColumnSpec::fixed(88.0),
            ColumnSpec::fixed(92.0),
        ];
        let widths = distribute_widths(600.0, &specs);
        assert_eq!(widths, vec![420.0, 88.0, 92.0]);
        assert_eq!(widths.iter().sum::<f32>(), 600.0);
    }

    #[test]
    fn multiple_weighted_columns_fill_exact_target_without_overflow() {
        let specs = [
            ColumnSpec::flex(64.0, 1.0),
            ColumnSpec::flex(64.0, 1.0),
            ColumnSpec::flex(64.0, 1.0),
        ];
        let widths = distribute_widths(301.7, &specs);
        assert_eq!(widths.iter().sum::<f32>(), 301.0);
        assert!(widths.iter().all(|&w| w >= 100.0));
    }

    #[test]
    fn all_fixed_columns_scale_proportionally_when_surplus_exists() {
        let specs = [ColumnSpec::fixed(50.0), ColumnSpec::fixed(100.0)];
        let widths = distribute_widths(300.0, &specs);
        assert_eq!(widths, vec![100.0, 200.0]);
    }

    #[test]
    fn auto_columns_ignores_subpixel_jitter_and_resyncs_on_resize() {
        let specs = [ColumnSpec::flex(100.0, 1.0), ColumnSpec::fixed(80.0)];
        let mut cols = AutoColumns::default();

        assert!(cols.needs_sync(400.0, specs.len()));
        assert!(cols.sync(400.0, &specs));
        assert_eq!(cols.width_for(0, &specs), px(320.0));
        assert_eq!(cols.width_for(1, &specs), px(80.0));

        // Sub-pixel jitter does not trigger refresh (preserves manual drags).
        assert!(!cols.needs_sync(400.4, specs.len()));
        assert!(!cols.sync(400.4, &specs));

        // Real panel resize recomputes widths.
        assert!(cols.needs_sync(500.0, specs.len()));
        assert!(cols.sync(500.0, &specs));
        assert_eq!(cols.width_for(0, &specs), px(420.0));
    }

    #[test]
    fn resync_applies_last_width_to_new_dynamic_schema() {
        let mut cols = AutoColumns::default();
        let initial = [ColumnSpec::flex(80.0, 1.0), ColumnSpec::flex(80.0, 1.0)];
        assert!(cols.sync(400.0, &initial));

        let next = [
            ColumnSpec::flex(100.0, 2.0),
            ColumnSpec::flex(80.0, 1.0),
            ColumnSpec::flex(80.0, 1.0),
        ];
        cols.resync(&next);
        let sum: f32 = (0..3)
            .map(|i| f32::from(cols.width_for(i, &next)))
            .sum();
        assert_eq!(sum, 400.0);
    }
}

//! IPO calendar rows, scraped from iposcoop.com by the server.

use gpui_kit::{
    App, Context, IntoElement, Window,
    component::table::{Column, TableDelegate, TableState},
};

use crate::tr;
use crate::widgets::datatable::{self, AutoColumns, AutoWidthTable, ColumnSpec, DataPage, Loadable};

const COLUMN_SPECS: [ColumnSpec; 7] = [
    ColumnSpec::flex(120., 2.5),
    ColumnSpec::flex(64., 0.5),
    ColumnSpec::flex(120., 2.0),
    ColumnSpec::flex(88., 0.7),
    ColumnSpec::flex(72., 0.6),
    ColumnSpec::flex(72., 0.6),
    ColumnSpec::flex(100., 0.8),
];

#[derive(Clone)]
pub struct IPODelegate {
    page: DataPage<crate::data::api::IpoItem>,
    cols: AutoColumns,
}

impl IPODelegate {
    pub fn new(data: Vec<crate::data::api::IpoItem>) -> Self {
        Self {
            page: DataPage {
                rows: data,
                ..Default::default()
            },
            cols: AutoColumns::default(),
        }
    }

    /// Columns are built per call so a language switch retranslates the
    /// headers on the next render.
    fn column(&self, col_ix: usize) -> Column {
        let width = self.cols.width_for(col_ix, &COLUMN_SPECS);
        match col_ix {
            0 => Column::new("company", tr!("app.calendar.ipo.company")).width(width),
            1 => Column::new("symbol", tr!("app.calendar.ipo.symbol"))
                .width(width)
                .resizable(false),
            2 => Column::new("managers", tr!("app.calendar.ipo.managers")).width(width),
            3 => Column::new("shares_millions", tr!("app.calendar.ipo.shares_millions"))
                .width(width)
                .resizable(false),
            4 => Column::new("price_low", tr!("app.calendar.ipo.price_low"))
                .width(width)
                .resizable(false),
            5 => Column::new("price_high", tr!("app.calendar.ipo.price_high"))
                .width(width)
                .resizable(false),
            6 => Column::new("expected_date", tr!("app.calendar.ipo.expected_date"))
                .width(width)
                .resizable(false),
            _ => Column::new("", ""),
        }
    }
}

impl Loadable for IPODelegate {
    type Row = crate::data::api::IpoItem;

    fn page_mut(&mut self) -> &mut DataPage<Self::Row> {
        &mut self.page
    }
}

impl AutoWidthTable for IPODelegate {
    fn needs_column_sync(&self, available: f32) -> bool {
        self.cols.needs_sync(available, COLUMN_SPECS.len())
    }

    fn sync_column_widths(&mut self, available: f32) -> bool {
        self.cols.sync(available, &COLUMN_SPECS)
    }
}

impl TableDelegate for IPODelegate {
    fn columns_count(&self, _: &App) -> usize {
        COLUMN_SPECS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.page.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        self.column(col_ix)
    }

    fn loading(&self, _cx: &App) -> bool {
        self.page.is_loading
    }

    fn render_loading(
        &mut self,
        _size: gpui_kit::component::Size,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        datatable::loading_view()
    }

    /// A failed fetch clears the rows; say so instead of the bare icon.
    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        datatable::empty_view(tr!("app.calendar.ipo.empty").to_string().into(), cx)
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let row = &self.page.rows[row_ix];

        match col_ix {
            0 => row.company.to_string(),
            1 => row.symbol.clone(),
            2 => row.managers.clone(),
            3 => row.shares_millions.to_string(),
            4 => row.price_low.to_string(),
            5 => row.price_high.to_string(),
            6 => row.expected_date.clone(),
            _ => String::new(),
        }
    }
}

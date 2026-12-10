//! Settings → General: UI language, the theme colors, and the chart
//! defaults (history data source + the screener chart view's timeframe).

use gpui_kit::{
    Entity, SharedString,
    component::{
        color_picker::{ColorPicker, ColorPickerState},
        label::Label,
        setting::{SettingField, SettingGroup, SettingItem, SettingPage},
    },
};

use crate::tr;
use crate::utils::settings::{self, ChartTimeframe};
use crate::utils::state::AppState;
use crate::utils::AppIcon;
use crate::widgets::kline::Timeframe;
use crate::windows::settings::SettingsWindow;

fn language_field() -> SettingField<SharedString> {
    SettingField::dropdown(
        settings::LANGUAGES
            .iter()
            .map(|(code, name)| (SharedString::from(*code), SharedString::from(*name)))
            .collect(),
        |cx| cx.global::<AppState>().settings.language.clone().into(),
        |value, cx| {
            rust_i18n::set_locale(&value);
            settings::update_settings(cx, |s| s.language = value.to_string());
        },
    )
    .default_value(settings::LANGUAGES[0].0)
}

/// K 线历史数据源下拉:变更即落盘,已开图表经 AppState 观察者自动重拉。
fn bar_source_field() -> SettingField<SharedString> {
    SettingField::dropdown(
        [
            (SharedString::from("alpaca"), tr!("app.chart.source_alpaca")),
            (SharedString::from("finviz"), tr!("app.chart.source_finviz")),
        ]
        .to_vec(),
        |cx| {
            let source = cx.global::<AppState>().settings.chart.bar_source;
            SharedString::from(
                match source {
                    protocol::rpc::BarSource::Alpaca => "alpaca",
                    protocol::rpc::BarSource::Finviz => "finviz",
                }
                .to_string(),
            )
        },
        |value, cx| {
            let source = match value.as_ref() {
                "finviz" => protocol::rpc::BarSource::Finviz,
                _ => protocol::rpc::BarSource::Alpaca,
            };
            settings::update_settings(cx, |s| s.chart.bar_source = source);
        },
    )
    .default_value(SharedString::from("alpaca"))
}

/// 筛选器 Chart 视图的 K 线周期下拉:变更即落盘,已开的筛选器面板经
/// AppState 观察者清空图卡重建。
fn screener_timeframe_field() -> SettingField<SharedString> {
    SettingField::dropdown(
        Timeframe::ALL
            .iter()
            .map(|tf| {
                (
                    SharedString::from(tf.as_str()),
                    SharedString::from(crate::widgets::kline::timeframe_item_label(*tf).to_string()),
                )
            })
            .collect(),
        |cx| {
            SharedString::from(
                cx.global::<AppState>()
                    .settings
                    .chart
                    .screener_timeframe
                    .0
                    .as_str(),
            )
        },
        |value, cx| {
            let Some(tf) = Timeframe::parse(value.as_ref()) else {
                return;
            };
            settings::update_settings(cx, |s| s.chart.screener_timeframe = ChartTimeframe(tf));
        },
    )
    .default_value(SharedString::from(Timeframe::default().as_str()))
}

impl SettingsWindow {
    fn color_field(&self, picker: &Entity<ColorPickerState>) -> SettingField<SharedString> {
        let picker = picker.clone();
        SettingField::render(move |_, _, _| ColorPicker::new(&picker))
    }

    pub(super) fn general_page(&self) -> SettingPage {
        let mut colors_group = SettingGroup::new().title(tr!("app.settings.colors"));
        for (field, picker) in self.tone_pickers() {
            colors_group = colors_group.item(
                SettingItem::new(tr!(field.label_key()), self.color_field(picker))
                    .description(tr!(field.desc_key())),
            );
        }

        super::settings_page("app.settings.general", AppIcon::Settings)
            .group(SettingGroup::new().item(SettingItem::new(
                tr!("app.settings.language"),
                language_field(),
            )))
            .group(
                SettingGroup::new()
                    .title(tr!("app.settings.chart"))
                    .description(tr!("app.settings.chart_desc"))
                    .item(
                        SettingItem::new(
                            tr!("app.settings.chart_source"),
                            bar_source_field(),
                        )
                        .description(tr!("app.settings.chart_source_desc")),
                    )
                    .item(
                        SettingItem::new(
                            tr!("app.settings.chart_screener_timeframe"),
                            screener_timeframe_field(),
                        )
                        .description(tr!("app.settings.chart_screener_timeframe_desc")),
                    )
                    .footer(|_, _| Label::new(tr!("app.settings.chart_hint"))),
            )
            .group(
                SettingGroup::new()
                    .title(tr!("app.settings.theme"))
                    .description(tr!("app.settings.theme_desc"))
                    .item(
                        SettingItem::new(
                            tr!("app.settings.color_primary"),
                            self.color_field(&self.primary_picker),
                        )
                        .description(tr!("app.settings.color_primary_desc")),
                    )
                    .item(
                        SettingItem::new(
                            tr!("app.settings.color_bullish"),
                            self.color_field(&self.bullish_picker),
                        )
                        .description(tr!("app.settings.color_bullish_desc")),
                    )
                    .item(
                        SettingItem::new(
                            tr!("app.settings.color_bearish"),
                            self.color_field(&self.bearish_picker),
                        )
                        .description(tr!("app.settings.color_bearish_desc")),
                    )
                    .footer(|_, _| Label::new(tr!("app.settings.theme_hint"))),
            )
            .group(colors_group)
    }
}

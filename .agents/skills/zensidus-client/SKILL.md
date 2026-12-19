---
name: zensidus-client
description: 'Architecture, conventions and hard-won pitfalls of the ZenSidus client crate (crates/client): window management (AppWindow/DockWindow, singleton vs multi-instance, WindowRegistry, persistence, gpui-kit Root wrapper, the main-window quit dialog), the dock panel system (hand-written Panel trait with DataEntity/refresh, no macro), the data layer (crates/client/src/data.rs: DataRequest fetch orchestration, data/api typed RPC queries, data/stream StreamHandle+NewsPump subscription encapsulation, data/format shared formatters — the panels'"'"' only data outlet; panels never touch protocol/ServerClient/hub), widgets/dialog + widgets/datatable conventions (DataPage, AutoColumns/AutoWidthTable responsive column widths, typed screener cells + column sorting), status bar/message center, settings persistence, i18n/theme. Use when touching any file under crates/client — adding windows or panels or dialogs, changing window open/close/persistence behavior, wiring server data into panels, or debugging "window not found", dialogs crashing the app, layouts not restoring, settings being reset, or "already being updated" reentrancy. For the server crate see the zensidus-server skill.'
---

# ZenSidus Client (crates/client)

项目级技能:client crate 的架构决定与**实测陷阱**。GPUI/gpui-kit 框架机制
(element/entity/context/async/组件选型)见 `gpui-kit` 与 `gpui-kit-design-guides`
技能,本文件不重复;但**本 fork + 本项目已踩过**的 API 事实在下方速查节。
server crate(协议/部署/上游对接)见 `zensidus-server` 技能;上游 SDK
(Alpaca/Finviz)细节见 `anysdk` 技能。

## 项目地图

```
crates/client/src/
├── lib.rs               # i18n! + bootstrap()(目录/日志/settings/locale)+ init_app()
│                        # (gpui_kit::init/theme/MessageLog/http/AppState);main.rs 只是
│                        # 它们的薄壳(examples/ 已删除,临时截图载体用完即删,见验证清单)
├── main.rs              # bootstrap → init_app → panels::init → windows::init →
│                        # prompt_connect(lib.rs:主窗口已恢复且地址已配置时自动弹
│                        # 动态码对话框;无启动自动连接)
├── data.rs              # ★ 数据层入口(2026-11-23 重构,面板唯一数据出口):
│                        # DataRequest<T> 拉取编排原语(离线静默跳过/代数防乱序/
│                        # 失败自动进消息中心)+ server_client() 访问器。
│                        # ⚠ 重入约束:run() 的 begin 阶段会同步 update 目标
│                        # 实体——实体在自己的 update 周期内不能对自己 run
│                        # (DataEntity=Self 的面板如 MarketScreener 走手写
│                        # 编排:同步半段直接改字段,异步回写经 spawn)
├── data/api/            # 类型化 RPC 查询(每域一文件:bars/calendar/news/
│                        # screener/snapshot/text),一个查询 = 一个 pub fn,
│                        # 只发请求+解包响应变体;DTO 全部在此重导出(调用方
│                        # 不 import protocol)
├── data/stream.rs       # 订阅封装:Wish(统一意愿:symbols/trades/quotes
│                        # + 规则字段)→ hub SymbolWish + 过滤 StreamSpec 派生;
│                        # StreamHandle<T>(一个消费者一个句柄:hub 状态观察、
│                        # 泵启停、退订、on_release 守卫全封装)+ StreamConsumer
│                        # trait(STAGE/on_status/apply_batch);NewsPump+
│                        # NewsConsumer(市场新闻推送泵);BookSide(quote 单侧
│                        # price>0 规则);connected()/on_status_change()
├── data/format.rs       # 共用展示格式化(ts/date/clock 本地时间、quote/volume/
│                        # size、millions/dollars/signed_pct——后者待 server
│                        # 强类型后删),带单测
├── panels.rs            # Panel trait(const NAME/ICON/TITLE_KEY + new(info) + refresh
│                        # 静态钩子 + default_title)+ PanelSpec 总表 all()(驱动注册与
│                        # 菜单)+ open_in_center(按名走 PanelRegistry)+ fresh::<P>
│                        # + refresh_button;宏已删除,面板全部手写
├── panels/*.rs          # 面板本体(12 个;quote 单票行情=Bid/Ask 双表、trades 逐笔
│                        # 成交表(时间列在最后)、chart=K 线面板(kline 组件 +
│                        # 周期下拉 + 持久化)、screener/stock=全行同宽分段开关
│                        # Table|Chart(Chart 段内嵌周期下拉;Chart 为虚拟滚动
│                        # K 线卡列表带竖向滚动条 + 列头数值排序);experiment
│                        # 仍为占位):手写五件套脚手架;数据在 DataEntity delegate。
│                        # 行情消费者实现 StreamConsumer(quote/trades/chart/
│                        # watchlist/market-screener/ETF 窗口);RPC 表格走
│                        # load_rows/DataRequest + data::api 查询
├── widgets/dialog/      # 跨窗口共用的对话框:open_*(window, cx, …) 入口(confirm 通用
│                        # 确认 + dialog_footer / translate / search_symbol / screener_preset /
│                        # auth_code 连接动态码,状态条 Popover 与设置页共用;
│                        # translate/search 走 data::api::text)
├── widgets/kline.rs     # K 线图组件(纯自定义;chart 面板 + 筛选器 Chart 视图
│                        # 共用;**全项目唯一自绘 Element**——其余 UI 一律 GPUI
│                        # Kit 组件组合,不得新增自绘):state(KlineState 实体:
│                        # bars/viewport + apply_trade 实时蜡烛构建(桶收盘
│                        # 倒计时边界也在 state))、
│                        # element(自定义 Element 三阶段绘制+指针交互;
│                        # wheel_zoom 开关、with_id 多实例)、
│                        # scale(纯几何/刻度/美东标签,单测)、card(KlineCard:
│                        # 列表用图表卡=ticker 名+Kline+Spinner)、
│                        # kline.rs 公共入口:load_history(Bars RPC,经
│                        # DataRequest,离线静默/代数防乱序)+
│                        # timeframe_menu(扁平菜单,值后带单位词,单位切换处
│                        # 分隔线)+ timeframe_item_label。周期 11 档:分
│                        # 1/2/3/5/10/15/30、时 1/2/4、日/周/月(Alpaca 串透传)。
│                        # 数据两条线:历史走 Bars RPC(切换标的/周期时拉取),
│                        # 此后实时蜡烛**全部由 trade 流逐笔构建**——
│                        # KlineState::apply_trade 按当前周期归桶(盘中分钟桶/
│                        # 1D 美东日界/周界/月界):同桶增量(close/high/low/
│                        # volume=size 累加/vwap 量加权/count)、越桶开新根、
│                        # 迟到丢弃;不再消费 DailyBar/MinuteBar/UpdatedBar
│                        # 推送,无 BARS 意愿(SymbolWish.bars 已退役)。
│                        # 右轴最新价价签上方有**当前桶收盘倒计时**(muted
│                        # Tag,Timeframe::bucket_end_ms 按当前时钟现算,
│                        # ChartPanel 每秒定时器 notify 驱动重绘)。
│                        # ⚠ PaintQuad 的 BorderStyle::Dashed 在零高度/零宽度 bounds
│                        # 上被剔除(边框几何依赖 bounds 面积)——虚线要自绘分段
│                        # 实心 quad;Element::paint 里的 window.current_view()
│                        # 合法,但鼠标回调(事件分发期)里调用会 panic,须在 paint
│                        # 时捕获 view id 带入闭包。
│                        # ⚠ 自绘图表的指针判定不要用 Hitbox::is_hovered:dock/悬浮
│                        # 层场景下遮挡感知 hit-test 会瞬时报 false,把交互冻结在
│                        # 旧位置(实测);用元素自身的 bounds.contains(事件坐标)
│                        # 判定,事件驱动+cx.notify(view)。
│                        # ⚠ 坐标语义要一刀切:交互 cell 若存"元素相对坐标"
│                        # (e.position − bounds.origin),消费它的几何函数
│                        # (ix_at/price_at 等)就必须以元素相对为基准;若几何
│                        # 以窗口绝对为基准(内部减 bounds.origin),入口先加回
│                        # origin。origin=(0,0) 的裸窗口会掩盖混用 bug,验证
│                        # 必须用 origin≠0 的嵌套场景。
│                        # ⚠ 自动化验证时用户的真实鼠标会与 SetCursorPos 竞争,
│                        # 截图落点可能根本不是合成位置——以探针日志为准。
│                        # ⚠ v_virtual_list:条目宽度按"测量条目 0"推断,卡片不带
│                        # 显式 w_full 会退化成内容宽 → 里面的 K 线 plot_w=0 →
│                        # paint_axes 的 clamp 区间反转 panic(min>max)。K 线元素
│                        # 对退化尺寸(plot_w/h < 60)必须只画底色提前返回,
│                        # clamp 的上界一律 .max(下界) 兜底。
├── widgets/picker.rs    # StringPicker:watchlist 分组 / screener preset 共用的单选 Combobox 壳
├── widgets/datatable/   # TableDelegate 实现,按族分目录(calendar/{economic,earnings,ipo}、
│                        # news/{stock,market}、screener/{stock,market}、quote、trades、
│                        # watchlist)= 面板的 DataEntity;layout.rs(ColumnSpec/AutoColumns/
│                        # AutoWidthTable/distribute_widths:由 table_render 经 on_prepaint
│                        # 测量容器宽度自动分配列宽);Loadable(page_mut + 默认 load_rows 协作,
│                        # 存储统一在 DataPage<Row>:rows/代数/loading/last_error)
│                        # + load_rows(经 data::DataRequest)统一"拉数据→loading→
│                        # 写回/报错"(market 是例外:merge 语义,见其面板注释);
│                        # error_view 补齐三态;measure_text 量宽给 fit_column
├── widgets/menu/        # 标题栏下拉菜单(app / panels / windows)及其动作安装器
├── windows.rs           # WindowType/WindowState/WindowRegistry + 持久化 + 启动恢复
│                        # + persist_open_windows(退出前批量回写几何,不 dump cache)
├── windows/app_window.rs# AppWindow trait:open_instance 里窗口根包 gpui-kit Root;
│                        # render_titlebar_left/right 钩子(右侧可放窗口级按钮)
├── windows/dock_window.rs # DockWindow trait:dock 创建/恢复/LayoutChanged 即时落盘
├── windows/main.rs      # 主窗口本体 + main/status_bar.rs(左:最新消息+历史 Popover;右:「服务器」label+连接色点,点击弹连接 Popover)
│                        # + main/close_event.rs(X → 退出对话框:取消 / 不保存 / 保存)
├── windows/settings.rs  # 设置窗口(text_setting 助手)+ settings/ 六页
│                        # (general——语言/主题色/图表默认值(数据源+筛选器周期,
│                        # settings.chart)/server——地址/代理/TLS/market_screener/
│                        # small_clock/logs/about——about 显示客户端与服务器的构建版本)
│                        # general/server/market_screener/small_clock/logs
├── windows/custom.rs    # 自定义 dock 窗口(多开,center-only)
├── windows/small_clock.rs # 小时钟(单例,PopUp;网络时间走 AppState 的 tokio runtime)
├── windows/etf_linkcalc.rs # ETF 联价器(多开,PopUp 窗口):ETF symbol/开盘价/倍数/两侧偏移公式
│                        # (break_price(侧) = index_level(etf_侧报价) + 该侧偏移 bid_offset/ask_offset,
│                        # 2026-12-19 起偏移按侧划分,取代旧 index_offset/long_short_offset——
│                        # 旧缓存字段被忽略不迁移;index_level 由 ETF 涨幅÷倍数反推,
│                        # **指数实时报价不订阅、不展示**,
│                        # 2026-12-19 起只订 ETF)+ 测试 + 窗口本体(两行两列对齐:ETF 行、
│                        # `×倍数|方向`+对应 ETF Bid/Ask 的**两个破点价位**;配色与 QuotePanel 统一
│                        # Bid=chart_bullish / Ask=chart_bearish;**纯 Quote 订阅**
│                        # `quotes: true, trades: false`,不拉 snapshot、不消费 DailyBar;
│                        # **开盘价完全手动设置**,正数即参与计算无日期门;换标的清空对应
│                        # 侧旧报价;设置按钮在标题栏 render_titlebar_right)
│                        # + etf_linkcalc/params_dialog.rs(窗口私有的参数对话框,不放
│                        # widgets/dialog;绑定 Dialog::on_ok + PressEnter 直接提交后
│                        # defer 关窗 + committed 防重入)
└── utils.rs             # app_dir + tr! 宏;utils/ 子模块:
                         # server(ServerClient:唯一对外 TCP 连接 + RPC;server/proxy.rs
                         # 可选 SOCKS5/HTTP CONNECT 代理隧道,含远程域名解析与可选认证)/
                         # settings(LANGUAGES/update_settings/Server 配置含 proxy)/
                         # theme / state(AppState + audio + hub +
                         # tokio_runtime)/
                         # message(MessageLog)/ icons / assets(rust-embed)/
                         # logging / actions(OpenPanel{name} + Open* 窗口动作)
```

数据层分工(2026-11-23 重构后,**Refactoring.md 阶段 1 完成**):**面板/对话框
的数据出口只有 `data/` 层**——panels/ 与 UI 组件禁止出现 `protocol::`、
`ServerClient`、`AppState::hub`(守门 grep 零命中)。

- **`data/api/`**:类型化 RPC 查询,一域一文件(bars/calendar/news/screener/
  snapshot/text),每查询一个 `pub async fn(server: &ServerClient, …) -> Result`;
  DTO(`Bar/NewsItem/EconomicItem/Cell/…`)全部在此重导出,调用方不 import
  protocol。
- **`data::DataRequest<T>`**:拉取编排原语——离线静默跳过(不置 loading 不报错,
  启动自动加载等 `Connected` 补)、fetch-generation 防乱序、失败自动进消息中心。
  `datatable::load_rows` 是它在表格上的薄包装;`DataEntity = Self` 的面板
  (MarketScreener)不能用(见陷阱 10),走手写编排 + `data::server_client()`。
- **`data/stream.rs`**:订阅封装。`Wish`(统一意愿)→ hub `SymbolWish` +
  后台过滤 `StreamSpec` 双派生;`StreamHandle<T>` + `StreamConsumer` trait
  (`STAGE/stream_handle/on_status/apply_batch`)封装全部 ~80 行泵生命周期
  (hub 状态观察、过滤泵启停、退订、on_release 守卫);`NewsPump` +
  `NewsConsumer` 承载市场新闻推送;`connected(cx)`/`on_status_change` 给
  非流消费者用。
- 底座不变:`utils/server.rs` 的 `ServerClient` 仍是唯一对外 TCP(自动重连/
  心跳/RPC id 路由,推送帧映射回 anysdk `StockMessage`,`stream_dispatch`
  过滤级联不变);hub 在 `utils/state/hub.rs`(`SymbolWish` 并集聚合 +
  Connected 重放 + staleness 看门狗)。Alpaca/Finviz/DeepSeek 凭据在
  **server 侧** `server.toml`,客户端只持一次性动态码(连接对话框输认证器上的
  6 位码,30 秒过期;密钥 totp_secret 只在服务端配置,keyring 已于 2026-11 移除)。
server 侧架构与部署见 `zensidus-server` 技能;上游 SDK 细节见 `anysdk` 技能。

数据文件(`~/.zensidus/`):`settings.json`(全部状态:主题/语言/server 地址/
translate/watchlists/window_state 含各窗口 cache;动态码不落盘)、`logs/`
(每日滚动,排查先看)。

## 窗口管理模型(改动前必读)

### 窗口根必须包 gpui-kit Root(杀进程级陷阱)

`open_instance`(app_window.rs)里 `cx.open_window` 的闭包返回
`cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))`。
`WindowExt::open_dialog`/`push_notification` 经 `window.root::<Root>()` 找
overlay 插件;**裸视图根会在点击时 `expect(ROOT_MISSING)` 直接杀死进程**
(无窗口无 panic 窗口,只有 stderr)。激活/持久化路径忽略视图参数,包 Root
无副作用。新窗口一律走 `open_instance`,不要绕过。

### 类型与单例

- `WindowType`:`Main`/`Settings`/`SmallClock` 单例;`Custom(u32)`/`ETFLinkCalc(u32)`
  多开(Settings 是 `WindowKind::Dialog`,SmallClock 是 `PopUp`)
- 已开窗口登记在 `WindowRegistry`(Global,`HashMap<WindowType, OpenWindow>`,
  `OpenWindow { handle: AnyWindowHandle, view: AnyWeakView }`)
- 两个匹配语义,**职责不同,不可混用**:
  - `find_open_window` → **精确 key**(`registry.0.get(&window_type)`)。
    判断"这个具体窗口"是否已开。若改成 `same_kind` 模糊匹配,多实例会互相
    顶掉(开 Custom #2 被当成 #1 已开)
  - `allocate_instance_id` → **家族匹配**(`same_kind`,同变体任意 id)。
    枚举该类已开实例,分配最小空闲 id(复用 id = 恢复旧位置与布局)。
    若改成精确相等,已开 id 列表永远为空 → 永远分配 1
- `Main.always_show() == true`:`show` 写死恒 true(关掉也恢复);
  `update_window_state` 里有硬规则兜底

### open/close 生命周期

- `open()` → `open_instance(window_type, cx)`:registry 精确查 → 已开则
  **defer 激活**(见陷阱 1)→ 返回;未开 → 从 settings 的 WindowState 取
  bounds/maximized/display_id/cache(bounds 为零则用 `default_bounds` 居中
  默认且不最大化)→ 组装 `WindowBounds::Windowed/Maximized` →
  `cx.open_window`(根包 Root)→ 注册 registry + `update_window_state(show=true)`
- `close()`(经 `hook_should_close` 挂在 `on_window_should_close`)→
  `dump_cache` + `mark_window_closed`:`persisted_geometry`(见陷阱 8)
  回写 bounds/maximized/display_id、`show = always_show()`、从 registry
  注销、保存 settings
- **退出路径不 dump 各窗口的 cache**:`persist_open_windows` 只回写几何。
  dock 布局靠 LayoutChanged 即时落盘所以无感;窗口有随用随变的状态
  (如 ETF 联价器参数)就必须在**变更时**经 `update_window_state` 写
  cache —— 只在 close 时 dump,退出应用不关窗口就丢(ETF 联价器
  2026-11-15 修过)。close 路径的 dump_cache 保留(幂等写同值)
- **退出不经过 close,也没有托盘**:唯一退出路径是主窗口的 X →
  `main/close_event.rs` 的退出对话框(取消 / 不保存=直接 `quit` / 保存=
  `persist_open_windows` 批量回写几何再 `quit`;主窗口不挂 `hook_should_close`)。
  **"保存"必须 `cx.defer(|cx| { persist_open_windows(cx); cx.quit() })`**:按钮
  点击处理器运行在主窗口自己的 update 内,直接调会让主窗口自己的
  `handle.update` 失败(陷阱 1),结果恰好只有主窗口位置不记——2026-11-02 实测
  修过。布局 cache 平时每次 `DockEvent::LayoutChanged` 已即时落盘,所以
  "不保存"实际只丢窗口几何

### 陷阱(全部实测踩过)

1. **窗口 update 重入 → 假 "window not found" → 误开新窗口**。
   `update_window_erased` 执行时会把窗口从 arena 槽 `Option::take` 出来;
   在**同一窗口自己的回调里**(如面板按钮 on_click)对它 `handle.update`
   会拿 None → Err。日志特征:每次操作伴随 `window not found` +
   `无效的窗口句柄` 三连(`~/.zensidus/logs`)。
   修法:**激活/操作已开窗口一律 `cx.defer(move |cx| handle.update(...))`**;
   存活判断用 `AnyWeakView::upgrade()`(只读,不碰 arena),绝不用
   `update` 的成败当探针
2. **判活与匹配语义**(见上,`same_kind` 家族 vs 精确 key 曾互串出两个 bug)
3. **gpui 本 fork 的返回值与惯例不同**:
   - `AsyncApp::update(f) -> R`(不包 Result;失败 panic/日志)
   - **区分两个 update 的返回**:`Entity::update`(先 upgrade 成强引用)返回
     裸 `R`,可以裸语句收尾;`WeakEntity::update` 返回 `Result<R>`(泵循环里
     `.is_err()` 判实体死亡)。混着写要么漏处理 Err 要么多余 `let _ =`
   - `WeakEntity::update -> Result<R>`;`App::open_window -> anyhow::Result`
   - `App::defer(f)` 存在且是 Effect;`cx.spawn` 是 `boxed_local`(不要求 Send)
   - 全局读取没有 `Global::global(cx)`,是 `ReadGlobal` trait
     (`use gpui_kit::ReadGlobal as _`);`Context::observe_global` 闭包**两参** `|_, cx|`
   - **`Task` 丢弃即取消**(platform_scheduler.rs:311 明文):`let _ = cx.spawn(...)`
     语句结束任务即被取消。一律 `cx.spawn(...).detach();`,且不要留 `let _ =`
     前缀(detach 返回 `()`,触发 clippy `let_unit_value`)
   - `gen` 是 edition 2024 保留关键字,不能当字段/变量名
   - `rust_i18n::locale()` 返回 `impl Deref<Target=str>`,`.as_str()` 走到
     str 的不稳定方法;用 `let locale = …; Lang::from(&*locale)`
   - **gpui-kit 0.10 起 `IntoElement` 对所有 `Element` 有 blanket 实现**:
     自定义 Element **不要手写** `impl IntoElement`(E0119 冲突),直接删掉
     手写实现即可
4. **Settings 反序列化是全有或全无**:旧 settings.json 解析失败 →
   `Settings::load` Err → **整个配置回退默认值**(主题/语言/Key 全丢)。
   现在 `Settings` 及所有嵌套结构都是**结构级 `#[serde(default)]`**(缺字段
   取 `Default`,有测试守着),新增字段/新增嵌套结构不用再单独标;但**改
   已有字段的类型或枚举变体名**仍会让整个文件解析失败——要么加
   `#[serde(alias)]`/自定义 deserialize 兼容,要么接受回退。另外**应用运行时
   该文件被锁**,外部改不了,且退出时会被内存数据覆盖回去
5. **改默认 dock 布局必须 bump 版本**:`dock_window::DOCK_VERSION`(全局)
   或某窗口覆写 `dock_version()`(如 Custom = 3)。恢复时校验版本,不符才
   回退默认布局;不 bump 的话用户存量 cache 永远盖住新默认
6. **资源一律走嵌入 Assets**(`crate::utils::Assets::get("icons/x.svg")` →
   `EmbeddedFile.data`,回退 gpui-kit 内置集),禁止 cwd 相对路径。
   **内置回退集只有 106 个图标**(`default-icons.txt`):`IconName::FolderPlus`
   这类常量存在但 SVG 不在集里 → 按钮渲染成空白。用前查
   default-icons.txt,或把 SVG 放进 app 的 assets/icons(trash.svg 即自带)。
   音频用 `Decoder::try_from(Cursor::new(bytes))`,注意 channel 的泛型要显式标注
7. **gpui 根元素必须 `size_full()`**:窗口 root(`Render::render` 的返回)或
   `render_window` 的 v_flex 若没有 `size_full()`,高度塌缩为内容高度,窗口
   其余部分是**未绘制的清屏色(白)**,看起来像"内容区白屏/不完整"。
   特征:标题栏/tab 条正常,下面一片纯白且无任何文字。容器中间包一层裸
   `div()` 同理(要 `div().size_full()` 或改用 v_flex)。实测案例:加菜单栏时
   外层套 `on_actions(div(), cx)`,内层 v_flex 的 size_full 以它为基准归零,
   整个 dock 内容区变白。另注意 `size_full/w_full/h_full` 是 **`Styled` trait**
   的方法——trait 不在作用域时报 E0599("no method size_full"),极易误判为
   "这个类型没有该方法"。验证白屏真伪:PrintWindow(PW_RENDERFULLCONTENT)
   直接截窗口本体,CopyFromScreen 截全屏受 z-order 干扰
8. **保存窗口几何必须用 `window.window_bounds()`,禁止 `window.bounds()`**。
   `bounds()` 报告的是 WM_MOVE 的客户区原点;重开路径(`adjusted_window_rect`)
   把保存的客户区向外扩"不可见边框"且边框被**对半切分**——而 Windows 实际
   上边框是上 0 / 下 ≈7px,不对称 → 每轮 关闭→重启 Y 上移 3~4px,窗口
   逐步"往上爬"(宽度方向左右对称,所以 X 不漂)。
   修法:`windows::persisted_geometry(window)` 取 `window_bounds()`
   (平台基于 GetWindowPlacement,与恢复路径同一套数学,误差互消),
   拆出 `(bounds, maximized)`;恢复时组回 `WindowBounds::Windowed/Maximized`。
   `WindowState.maximized`(serde default)顺带持久化最大化状态。
   注意:窗口存于副屏负坐标区且贴近屏缘时,平台 `check_bounds` 会判
   "不在显示器内"而重新贴边定位——这是 gpui 的跨屏保护,与漂移无关
9. **合成点击自动化的坑(已放弃,UI 测试归用户)**:`GetWindowTextW` 对
   GPUI 窗口只读首字符('Z');主窗口几何在副屏负坐标区时 `SetCursorPos`
   静默失败、点击全部落空。**UI 上能看到的测试由用户手动做,自动化只做
   启动 + 截图验证渲染,交互测试给编号步骤清单**
10. **实体在自己 update 周期内不能 update 自己**(entity_map.rs
   "already being updated" 直接 panic,2026-11-23 实测):`DataRequest::run`
   的 begin 阶段会同步 update 目标实体,所以在观察者回调/`refresh` 钩子
   (`entity.update(|this| this.fetch())`)里对一个 `DataEntity = Self` 的
   面板跑 `DataRequest` 就是自重重入。判据:目标实体 ≠ 当前 update 中的
   实体——表面板的目标是 `TableState`(不同实体,安全);`DataEntity = Self`
   的面板(MarketScreener)fetch 走手写编排:同步半段直接改字段(`&mut self`
   在手),异步回写经 `cx.spawn`(见 `panels/screener/market.rs::fetch`
   顶部注释)

## 面板系统(宏已删除,全部手写)

- **`Panel::NAME` 是持久化布局的主键,发布后不可改**;未知 name 会以
  占位面板形式往返不丢。`panel_name()` 必须返回 `Self::NAME`(注册与持久化
  用的是同一个常量,两边不一致布局就恢复不出来)
- **面板总表 `panels::all()`**(`[PanelSpec; N]`,由各类型的 `spec()` 组成):
  `panels::init` 按它注册,打开面板走**单一动作** `actions::OpenPanel { name }` →
  `open_in_center(area, name, …)` → `PanelRegistry::build_panel`(与布局恢复
  同一条路)。"Panels" 菜单在 `widgets/menu/panels.rs` 按族(news/screener/
  calendar)分组为子菜单,族内条目用短标签(省族词,如 "Economic"),引用
  面板类型常量。**新增面板 = 实现 + `all()` 加一行 + 菜单补一行**,不碰 actions
- 每个面板手写五件套(参考 `panels/watchlist.rs` 最完整):
  1. `impl Panel`(crate trait):`type DataEntity`(面板的数据实体,纯占位
     面板用 `()`)、`const NAME/ICON/TITLE_KEY`、`new(window, cx, info)`
     (**new/restore 已合并**,info 是持久化 payload)
  2. `impl gpui_kit::base::dock::Panel`:`panel_name() { Self::NAME }`;可覆盖
     `dump`(写 `PanelInfo::Panel(json!(…))`,`PanelState::new(Self::NAME)`)、
     `set_active(active)`(tab 切换:隐藏退订/激活补订的标准挂点)、
     `on_removed`(面板移除清理)
  3. `impl EventEmitter<PanelEvent>`
  4. `impl gpui_kit::Focusable`
  5. `impl gpui_kit::component::dock::Panel`:`title` 静态标签直接
     `Self::default_title()`(ICON + TITLE_KEY),动态标签(StockNews/StockScreener)
     用 `panel_title(Self::ICON, label)`;可覆盖 `toolbar_buttons`(刷新按钮用
     `refresh_button::<Self>(id, table.downgrade())`)/`dropdown_menu`/
     `title_suffix`/`tab_name`
  6. `impl Render`
- **`refresh(entity: WeakEntity<Self::DataEntity>, cx)` 是静态钩子**,语义 =
  "把数据从源重载进 DataEntity";`new` 构建时调用一次 = 启动自动加载;
  数据变化(搜索确认/设置变更)也复用它。需要额外上下文(如 symbol)就
  下沉进 delegate——refresh 只拿得到 DataEntity 的弱引用。
  **启动时 server 未连接 = 静默跳过**(不发请求、不进消息中心),表格面板
  在 `new` 里再接一行 `crate::panels::reload_on_connect::<Self>(table.downgrade(), cx)`,
  连接建立(含重连)后自动补一次加载
- **远程表格统一走 `datatable::load_rows(table, error_title, |server| async {…}, cx)`**:
  delegate 实现 `Loadable`(`type Row` + `page_mut`,存储在
  `DataPage<Row>`——rows/代数/loading/last_error,后两者有默认协作方法),
  helper 是 `data::DataRequest` 的表格包装:置 loading → spawn → 写回 rows 或
  clear + `message::error`;**离线时静默 return**(不置 loading、不报错)。
  `render_loading`/`render_empty`/错误态用 `datatable::loading_view()` /
  `empty_view(text, cx)` / `error_view(err, cx)`(错误态默认只进消息中心,
  last_error 仅记录)
- **列头本地化(语言切换即时生效)两个条件缺一不可**:`column()` **实时 `t!` 生成** Column(Watchlist/IPO/StockNews/Economic 模式;把 `t!` 快照进 `columns` 字段则切换后仍是旧串)+ 面板注册 `observe_global_in::<AppState>`(数据不依赖 settings 的面板 observer 只 `cx.notify()`)。Screener 表头来自 CSV 数据本身,语言无关
- **DataTable 响应式列宽**(2026-12 起,全表统一经 `widgets/datatable/layout.rs` +
  `datatable::table_render`):`gpui-component` 的 `Column::width` 是静态像素值,
  不会随 Panel 宽缩放。所有表 delegate 须持有 `AutoColumns` 并实现
  `AutoWidthTable`(`needs_column_sync`/`sync_column_widths`,按
  `ColumnSpec { min, weight }` 声明最小可读宽与弹性权重)。`table_render` 外包
  `div().size_full().relative().on_prepaint(...)` 量容器宽度,扣除
  `TableDelegate::render_last_empty_col` 内置的 `w_3`(`0.75 * rem_size`) 尾列
  占位避免铺满时误出横向滚动条;仅当宽度变化 ≥1px 或列数变化时 `cx.defer`
  调用 `sync_column_widths + table.refresh(cx) + cx.notify()`——因此用户手动拖拽
  列宽或双击 `fit_col` 在面板尺寸不变期间完整保留,拖动面板尺寸时再重算。
  - 动态列表格(`StockScreenerDelegate`):换数据/表头时在 `set_data` 调
    `cols.resync(&col_specs)` 立刻按上次容器宽度分配;`perform_sort` 同时把排序
    状态写回 `self.columns[i].sort`,防止缩放面板触发 `table.refresh(cx)` 时丢失
    排序箭头。
  - 并排双表(`QuotePanel`):左右 `flex_1()` 容器须带 `.min_w_0()` 才严格平分宽。
- **市场筛选器多表居中 + 超宽滚动**(panels/screener/market.rs):每个交易所子表
  保持固定宽 `160px`(`ExchangeTableDelegate` 的 2 列自动铺满卡片)。多表行**不可**
  在 `overflow_x_scroll()` 上直接 `.justify_center()`(超宽时左侧会溢出到负坐标滚
  不到);须采用外层 `h_flex().overflow_x_scroll()` + 内层
  `h_flex().flex_shrink_0().min_w_full().justify_center()`:未超宽时内层等于视口
  宽实现居中,超宽时内层按内容撑开向右自然滚动。
- **动态列表格**(StockScreener 的 CSV 导出):headers → Column(`.sortable()`),
  行是**强类型 Cell**(`data::api::Cell { text, value }`——server 定型,text
  保原文显示,value 是解析数值(K/M/B/% 折算));列头三态点击排序走
  `perform_sort` → `sort_rows`(数值列按 value、无值沉底、纯文本列按 text,
  Default 恢复 Finviz 原序,原始行序存 `unsorted`);**换列后必须
  `TableState::refresh(cx)`**(列组是构造时快照,见陷阱);双击列宽适配走
  `fit_column` → `datatable::measure_text`
- **数据下沉**:TableDelegate 等数据实现放 `widgets/datatable/`,目录与
  `panels/` 同构(族根只做声明 + re-export):`calendar/{economic,earnings,ipo}.rs`、
  `news/{stock,market}.rs`、`screener/stock.rs`,独立面板平铺(`watchlist.rs`)。
  外部一律用 `crate::widgets::datatable::XDelegate`。面板 = UI 壳 + 订阅/生命周期;
  delegate 持有 group/symbols/quotes 这类数据,面板只发指令。**"设置变了→我的选择还在吗"
  的回退逻辑也在 delegate**(`WatchlistDelegate::reload_from_settings` /
  `StockScreenerDelegate::sync_with_settings` 返回是否变化);面板观察者的顺序固定
  为:**先让 delegate 同步,再按 delegate 的结果设 picker**(反过来 picker 会
  停在空白——已踩过)
- 生命周期清理双保险:`on_removed` + `cx.on_release`(都要幂等)
- 布局操作:`panels::open_in_center(area, name, …)`(往 center 加 tab);
  默认布局用 `panels::fresh::<P>(window, cx)` 建实例;
  `DockWindow::reset_layout`(重建默认并落盘)
- **面板状态变更要主动落盘**:dock 布局只在 `DockEvent::LayoutChanged` 时
  dump,面板自身的状态变化(如图表的标的/周期)**不触发该事件**,退出路径
  又只回写几何——状态变更处必须显式调
  `windows::persist_window_dock(window.window_handle(), cx)`(registry 里每个
  窗口带 persist 闭包 → `AppWindow::persist_dock_layout`,dock 窗口转发
  `DockWindow::persist_layout` 整树重 dump)。**调用点必须 `cx.defer`**:
  面板在自己的 update 里同步触发,dock dump 逐个 update 面板实体会撞上
  "already being updated" 重入崩溃(实测)
- **面板内的弹出选择器**(周期/开关类):`toolbar_buttons` 的 `Vec<Button>`
  契约装不下弹出锚定元素——用 `title_suffix` 钩子承载(任意 IntoElement,
  `Button::dropdown_menu(...)` 包一层即可),它渲染在标题栏工具区左侧
- **同屏多个自绘元素必须各自显式元素 id**(`Kline::with_id`):默认 id 相同
  时元素局部状态(光标/拖拽)跨实例互串
- **嵌入可滚动列表的自绘元素关掉滚轮消费**(`Kline::wheel_zoom(false)`):
  滚轮必须让位给列表滚动;列表本身要 `track_scroll(&handle)` + `flex_1().min_h_0()`
  才会响应滚轮并限制视口高度
- **Chart 历史数据源(2026-12 起)**:`BarSource{Alpaca,Finviz}` 在协议
  `Bars.source`(`#[serde(default)]` 兼容旧帧),唯一编辑入口在**设置窗口
  通用页**(`settings.chart.bar_source` + `settings.chart.screener_timeframe`,
  `ChartTimeframe` 经 `as_str`/`parse` serde 适配)。Chart 面板 `new` 读设置
  并 `observe_global_in` 在设置变更时 `set_bar_source` + 重拉历史(面板自身
  只持久化 symbol/timeframe);筛选器 Chart 视图同观察者把设置 diff 到
  `chart_source`/`chart_timeframe` 字段并清空图卡重建(其 Chart 段不再内嵌
  周期下拉)。服务端按 source 分发:Finviz 走 `finviz.stock_bars`(单标的、
  无进度帧、date 美东墙钟→ms,实测 Finviz 会输出非法 12h 制 `13:00 PM`,
  服务端 `normalize_ampm` 已兼容)。
  **周期档与数据源绑定**:`Timeframe::available(source)` — Alpaca 全 13 档,
  Finviz 只列原生 9 档(1/5/15 分、1/2/4 时、日/周/月;实测 `p=i2/i3/i10/i30`
  会被 Finviz 静默回落,展示层不提供);`Timeframe::effective(source)` 在
  Alpaca 独有档上按分钟宽度就近落档(2/3→1、10→5、30→15,与服务端
  `finviz_timeframe` 映射一致),数据源切换时 Chart 面板/筛选器图卡都用它
  归一当前周期再重拉。`timeframe_menu(current, items, on_pick, menu)` 的
  `items` 参数即 `Timeframe::available(source)`。
  纵向列表(外包 Div 挂 `vertical_scrollbar`),每项 260px 的 `KlineCard`
  (widgets/kline/card.rs:ticker 名 + Kline/Spinner);回调只收到可见范围——渲染
  按需,拉取也按需(`defer_in` 出帧后 `ensure_charts`:懒建
  `KlineState::new(tf)` + `set_symbol(ticker)` + `kline::load_history`)。
  卡片必须 `w_full`(虚拟列表条目宽度按"测量条目 0"推断,无显式宽度退化成
  内容宽 → plot_w=0 → clamp panic,见 kline 条目);结果 header 无 Ticker 列
  → Chart 分段不渲染并回落 Table;结果集/周期变化 → 清空全部图表状态重建;
  bars 为空的卡显示 Spinner;离线创建的卡在连接建立后自动重拉(status 订阅)。
  顶部的 Table|Chart 开关是**全行同宽手写分段控件**(segment_cell:同款
  tab_bar_segmented 令牌,激活段 pill 用 theme().secondary;Chart 段内嵌
  周期下拉——Tab 组件装不下下拉,别改回 TabBar)

## 全局数据与消息

- **设置落盘唯一入口**:`settings::update_settings(cx, |s| …)`(utils/settings.rs)
  —— `global_mut::<AppState>` 自动通知所有 `observe_global::<AppState>` 窗口
  (全窗口刷新零接线)+ **防抖落盘**(500ms 合并写,2026-11-09 起;真正写盘
  在 `flush_settings`,temp+rename 原子写;**settings.json 永无密钥**——
  server 端密钥只在服务端配置,客户端每次连接输 6 位动态码,keyring 已于 2026-11 移除)。
  **新增退出路径必须调
  `flush_settings`**(close_event 两按钮、`persist_open_windows` 结尾已接)。
  失败进消息中心;窗口几何/布局的 `update_window_state` 也走它。
  **Settings 及所有嵌套结构都是结构级 `#[serde(default)]`**,缺字段的旧文件
  照常加载(有测试 `partial_settings_file_loads` 守着),新增字段不用再单独标
- **文案**:`tr!("key")` / `tr!("key", name = v)` = `t!` 转 `SharedString`
  (2026-11-09 起统一:**全 crate 只用 `tr!`,不要 `use rust_i18n::t`**——
  返回类型直接是文本槽位要的 `SharedString`,免 `.to_string()/.into()` 拼接)
  (gpui-kit 所有文字槽位的类型);需要 `String` 做拼接时才用 `t!(..).to_string()`
- **凭据守卫**:RPC 消费方的在线守卫统一在 data 层——`DataRequest`/`load_rows`
  内置离线静默跳过(2026-11 起离线 RPC 一律不进消息中心);手写编排的兜底
  是 `data::server_client(cx) -> Result<ServerClient>`(对话框等错误内联展示
  的场景)。`ServerStatus::{label(), reason(), color(cx)}` 是状态条与设置页
  共用的展示映射
- **MessageLog**(utils/message.rs,Global):`message::{error,warning,info,success}`
  推送即通知 `observe_global::<MessageLog>` 观察者(状态栏/主窗口零接线);
  状态栏左侧显示 `last()`,点击弹 `latest_first()` 历史 Popover。
  **Hub 连接成败会自动推 success/error 消息**
- **Hub**(utils/state/hub.rs,Entity 挂在 AppState;2026-11 起替代
  旧 AlpacaHub 直连 Alpaca WS;面板侧经 `data/stream.rs` 的 `StreamHandle`
  消费,不直接碰 hub——守门规则):
  - 应用级唯一 server 连接(ServerClient,utils/server.rs);`set_symbols(EntityId,
    SymbolWish)` 按订阅者记录意愿(symbols + trades/quotes 两档),**只把并集的增减
    发给 server**(trades 意愿 → TRADES|DAILY,quotes 意愿 → QUOTES)——两个面板
    同看 NVDA 只订一次。server 侧 fan_out 按订阅符号纯路由(见
    zensidus-server 技能),客户端过滤级联(stream_dispatch)保留作双保险
  - **订阅重放在 hub**:ServerClient 自己自动重连(指数退避)但不保存订阅意愿,
    hub 监听其 `status()` 广播,每次 `Connected`(首连与重连)重发两个并集;
    `Failed(reason)`(动态码被拒 AuthFail 等永久错误)→ Failed + teardown
  - **server 版本**(About 页):Welcome 帧随认证下发 `version`,actor 经
    `version_tx` 广播,hub 的 `watch_version` 写入 `AppState.server_version`;
    断开/认证失败即清空(显示"未连接")
  - 新闻通道与 SymbolWish 同走 Hub 引用计数(`Hub::set_news(EntityId, bool)`):
    `NewsPump::new` 注册订阅并挂 `on_release` 退订,`on_removed` 显式
    `unsubscribe`,0→1 发 `Subscribe{symbols:[], NEWS}`,1→0 发
    `Unsubscribe{symbols:[], NEWS}`,重连在 `replay_subscriptions` 一并重放;
    server 按客户端订阅数 0↔1 驱动上游 `NewsStream::subscribe_all/unsubscribe_all`
  - 分发不经 hub:消费面板各自经 `StreamHandle` 的过滤泵拿批量
    `StockMessage`(已是 anysdk 形状,由 ServerClient 从协议帧映射),
    实现自己的 `apply_batch`;RPC 走 `data::api` 查询
  - **staleness 看门狗保留**:数据流在流而最新交易所时间戳落后本地钟 >15s →
    `server.force_reconnect()` 换新路由(订阅经 Connected 重放)
  - 连接入口 = **启动自动弹出**(prompt_connect,地址已配置时)/ 状态条色点 Popover / 设置页按钮 → **动态码对话框**
    (`widgets/dialog/auth_code.rs`,`hub.connect(code)`)——**6 格 OtpInput**
    (3+3 分组,只收数字;填满第 6 格经 `OtpEvent::Complete` 自动确认,
    Confirm 只在填满时提交)——码不落盘、每次连接输
    认证器上的 6 位码。**认证成功后 Welcome 下发会话令牌**,ServerClient actor
    在内存里持有它:之后的断线重连自动带令牌(`HelloAuth::Session`)免输码,
    服务端轮换下发新令牌。令牌失效(服务端重启 / 30 分钟 TTL / 被轮换)时服务端
    回 AuthFail → Failed 终态,重试无意义——重新点击连接输新码建链。
  - tokio Runtime 全 app 只有一个(AppState 持有,Drop 时 shutdown_background;
    构建失败则 hub 报 Failed 不 panic),hub 只存 Handle
- **状态栏**(windows/main/status_bar.rs):左 = 最新消息(级别色点 + 截断文本 +
  muted 时间;点击 Popover 历史 + Clear;无消息完全空白);右 = server 连接状态
  **「服务器」label + 色点**(label 复用 `app.settings.server`;状态文字在
  tooltip——曾按"色点 only"约定做过,2026-11-20 用户明确要求恢复 label),
  **点击弹连接 Popover**(状态行 + TCP 延迟 = 心跳 RTT,无样本显示 "—";服务器
  地址 = settings.server.addr;连接/断开按钮与设置页同语义 `hub.connect/disconnect`;
  latency 值随窗口重绘刷新,无独立定时器)

## 对话框(widgets/dialog)

- 入口函数模式:`open_*(window: &mut Window, cx: &mut App, …)`,从任意
  on_click 触发;`widgets/dialog.rs` 统一 `pub use` 导出
- **删除类确认一律 `open_confirm_dialog(window, cx, title, message, on_confirm)`**
  (watchlist 删组 / screener 删 preset 面板与设置页三处共用);自定义对话框的
  取消/确认按钮对用 `dialog_footer(id_prefix, on_confirm)`
- **状态实体在 open 之前创建**(dialog builder 是 `Fn` 会重跑;内层 `move`
  闭包用克隆的实体,不能把 builder 捕获的实体 move 进去)
- **异步结果必须强制重绘**(2026-11-15 实测,translate/search 已接):对话框
  内容构建器在**每次窗口重绘**时重跑,而对话框私有的裸状态实体
  (TranslateState/SearchSymbolState)**没有任何观察者** —— 响应落地后的
  `cx.notify()` 打在无人监听的实体上,界面纹丝不动;首屏结果"看得到"纯粹是
  hover/键盘交互在驱动重绘。修法:open 时捕获 `window.window_handle()`,
  异步写回后 `window_handle.update(cx, |_, window, _| window.refresh())`。
  加载态同理:fetch 开始把结果置回 None(Spinner)并同帧强制重绘,否则
  转圈也不可见
- **输入框焦点**:initial_focus `Cell<bool>` guard,builder 首跑
  `input.read(cx).focus_handle(cx).focus(window, cx)`,重跑不抢
- **Enter 确认与 `Dialog::on_ok`**(2026-12 实测修过):Input 的 key context 绑了
  enter/up/down,外壳 `on_key_down` 对 enter 不可靠——需同时处理两条路径并用
  `Rc<Cell<bool>>` (`committed`) 守卫防重入:
  1. 订阅 `InputEvent::PressEnter` 时,**直接在 `cx` 上提交数据**,再通过
     `cx.defer(move |cx| { let _ = window_handle.update(cx, |_, w, cx| w.close_dialog(cx)); })`
     关闭对话框。**禁止把提交逻辑放进同步 `window_handle.update`**——按键事件派发
     期窗口正在 update,同步 `window_handle.update` 会撞陷阱 1 失败且被 `let _ =`
     静默吞掉,导致"改完确认未保存";
  2. 同时给 `dialog.on_ok(...)` 绑定同一份提交回调并返回 `true`——否则焦点不在输入
     框内(如切完 Radio 按钮)按 Enter 会落入 `Dialog` 默认 `on_ok` 直接关窗不保存。
- **Dialog 宽度显式 `dialog.width(px(N))`**:不设时内容比它宽会静默裁切
- 翻译对话框(translate.rs):footer = from/to 语言下拉 + 刷新按钮;语言存
  `settings.translate`(rust-i18n locale 字符串,无枚举);切语言落盘但不
  自动重发,刷新才重发
- 搜索对话框(search_symbol.rs):Input Group(前置搜索图标 + 后置刷新按钮
  `.loading(searching)`);300ms 防抖 + generation 代数防乱序;**组内按钮
  on_click 要回焦输入框**(`input.read(cx).focus_handle(cx).focus(window, cx)`)
  否则抢焦点断键盘

## 常用配方

**新增面板**:复制 `panels/quote.rs` 脚手架(或 watchlist.rs 的完整版),
改 `NAME/ICON/TITLE_KEY`(TITLE_KEY 对应的 locale 两份都加);需要持久化 →
`dump` 写 `PanelInfo::Panel(json!())`、`new` 读 info;需要数据表 → delegate
放 `widgets/datatable/`(日历/新闻/筛选器族的进对应族子目录并在族根声明,
独立面板平铺)、实现 `Loadable` 与 `AutoWidthTable`(`AutoColumns` + `ColumnSpec`
接入自适应列宽)、`type DataEntity = TableState<D>`、
`refresh` 里调 `load_rows`(查询用 `data::api::*`,别碰 protocol);需要行情流 →
实现 `StreamConsumer`(STAGE/stream_handle/apply_batch,字段放
`StreamHandle<Self>`,offline/激活语义全在句柄里);需要隐藏退订 → 覆写
`set_active`(set_wish 空 wish + stop_pump);最后在
`panels::all()` 加一行——注册与打开动作自动跟上;菜单在
`widgets/menu/panels.rs` 补一行(族内条目用 `app.menu.item.*` 短标签)。

**新增对话框**:跨窗口共用的放 `widgets/dialog/x.rs`,写 `open_x_dialog(window, cx, …)`,
`widgets/dialog.rs` `pub use` 导出;**只服务一个窗口的放该窗口目录下**(如
`windows/etf_linkcalc/params_dialog.rs`,`pub(super)`)——widgets 不反向依赖
windows。两种都是:状态实体先行 + initial_focus guard;脚注用 `dialog_footer`;
回调需要改输入框(`set_value`/`set_placeholder`)时签名带 `&mut Window`;
**异步结果写裸状态实体的,完成时必须经 `window_handle` 强制重绘**(见对话框节
的陷阱)。

**新增窗口**:windows/ 下实现 `AppWindow`(new 里调 `hook_should_close`;
内容是面板布局再实现 `DockWindow`,center-only 覆写 `center_only`)→
`windows.rs` 加 `WindowType` 变体,并补齐 same_kind / instance_id / sort_key /
title / dock_name / default_bounds / window_options / init 的 match 分支
(编译器会逐个报缺)。单例=`default_window_type` 返回固定变体;
多开=覆写 `open` 用 `allocate_instance_id` 后 `open_instance`。
**必须走 `open_instance`**(Root 包装在里面)。打开入口 = `actions.rs` 加
`OpenX` 动作 + `widgets/menu/windows.rs` 加菜单项与 `on_action`。

**测试入口**:自动化测试在 `cargo test -p client --lib`(settings 往返、i18n 一致
性、data/format 格式化、datatable::layout 列宽分配、筛选器排序语义、ETF 联价器
公式)与 `cargo test -p server`(finviz 行
换算/周窗口/筛选单元格定型/hub 路由判定);对话框/搜索等交互目前
手动验证,正式入口以后做在标题栏菜单。

**i18n**:key 加进 `locales/en-us.yml` 和 `zh-cn.yml` 各一份,两份文件分节
结构完全同构(全局/菜单/窗口/panels 标题/面板文案/calendar 族/设置页/通用组件/
消息通知/log),新 key 放对应功能节;代码 `t!("app.xxx")`;带参数
`t!("key", name = value)`,文案里占位符是 **`%{name}`**
(写成 `{name}` 不会报错但永远不替换);tracing 日志文本走 `app.log.*`
(上游错误值作 `%{err}` 参数保持原文);删功能时同步清 key,别留孤儿。
翻译语言枚举用
语言值即 rust-i18n locale 字符串(`en-us`/`zh-cn`)。
**locale 名 = 文件名 stem,rust-i18n 精确匹配不折叠大小写**:`set_locale` 传了
不存在的名字(如 `en-US` vs 文件 `en-us.yml`)不报错,**全部 `t!` 返回裸 key**。
全项目统一**小写**(`en-us`/`zh-cn`),语言列表唯一来源是
`settings::LANGUAGES`(默认值、设置页下拉框都从它取),
`settings.rs` 的 `languages_match_locale_files` 测试守住文件名与常量一致。
另外 rust-i18n 4.2.4 的宏不向 cargo 登记 YAML 文件:**只改 YAML 不改 .rs 不会
重编译**,新 key 不生效先 `touch` 任一 .rs 或 `cargo clean -p client`。

**图标**:SVG 放 `assets/icons/`,统一 **lucide 线稿**:viewBox 24、
`fill="none"`、`stroke="currentColor"`、`stroke-width="2"`、圆角
(`stroke-linecap/linejoin="round"`);斜线图标在标题栏小尺寸光栅化显细,
允许光学补偿(`window-close` 是 2.3,文件头有注释);品牌 logo
(`zen-sidus.svg/.ico`)多色,除外。`utils/icons.rs`
的 `AppIcon` 登记变体;gpui-kit 内置图标先查 `default-icons.txt`(106 个)。

## 验证清单

1. `cargo check -p client --all-targets && cargo clippy -p client --all-targets &&
   cargo test -p client --lib`(当前 **clippy 零警告**,不要新增)
2. **UI 可见测试由用户手动做,自动化只做启动 + PrintWindow 截图验证渲染;
   交互链路给编号步骤清单**(合成点击已证明不可靠:窗口枚举只读首字符、
   副屏负坐标点击落空)。渲染截图载体:写**临时** `crates/client/examples/x.rs`
   (`bootstrap` + `init_app` 后直接 `cx.open_window` 构造窗口并包 Root,**不走
   `open()`**,这样不进 registry、不写用户 settings.json),按 PID 枚举窗口
   PrintWindow,截完**删掉**——仓库不保留 examples/
3. 手测点:开/关/重启后窗口位置与布局还原(主窗口走 X → 保存);单例重复
   打开 = 聚焦;Custom/ETFLinkCalc 多开与 id 复用;杀进程后布局仍在;面板
   隐藏/重显的订阅退订/补订
4. 排查 `~/.zensidus/logs/<日期>.log`;`window not found` 三连 = 陷阱 1;
   配置回退默认 = 陷阱 4
5. 改窗口/面板 serde 格式 → 检查 `~/.zensidus/settings.json` 兼容性
   (新增字段必须 `#[serde(default)]`)

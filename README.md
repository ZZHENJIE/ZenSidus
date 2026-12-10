# ZenSidus

基于 Rust 的美股行情桌面客户端(client)+ 自建行情中转服务(server)。

![platform](https://img.shields.io/badge/platform-Windows-blue) ![rust](https://img.shields.io/badge/rust-edition%202024-orange)

## 结构

```
crates/
├── client/           GPUI Kit 桌面客户端(窗口/面板系统、组件、主题、i18n、消息中心)
├── protocol/   client ↔ server 线协议(TCP + postcard 帧,唯一契约)
└── server/           自建行情中转服务(VPS 常驻,见 crates/server/README.md)
```

上游数据 SDK 在独立项目 [AnySDK](https://github.com/ZZHENJIE/AnySDK)
里,server 以 git 依赖 `anysdk` 引入(features = ["full"])对接 Alpaca
(股票/新闻 WS + REST)与 Finviz Elite;搜索/翻译/IPO 由 server 本地实现。

client 与 server 详见各自 `README.md`;开发约定与实测陷阱收录于项目级
skill(`.agents/skills/`)。

## 快速开始

```bash
cargo run -p server -- crates/server/server.toml   # 先起服务(cp server.toml.example 填凭据)
cargo run -p client                                # 再起客户端
```

客户端首次运行会在 `~/.zensidus/settings.json` 生成默认配置。在 **设置 → 服务器** 中
填入服务器地址(TLS 视部署而定);启动后主窗口会**自动弹出动态码对话框**(地址已配置时),输入认证器上的 6 位动态码(首次连接;之后断线重连自动复用会话令牌免输码,
客户端重启/服务端重启/超过 30 分钟未连才需重新输码)。连接状态见主窗口底部状态条。客户端唯一的对外连接就是这条
TCP——行情、新闻与全部查询都经由它。

## 功能

- **Watchlist**:分组管理标的,实时最新价/涨跌幅(多实例可看不同分组,相同
  标的共享一条订阅);Ctrl+点击行删除标的,标题栏搜索按钮添加标的
- **Stock News**:按 symbol 展示个股资讯(标题/来源/更新时间),点击行翻译标题,
  Ctrl+点击行打开原文;选择与加载状态按面板实例持久化
- **Market News**:全市场新闻流(标题/相关标的/来源/更新时间),RPC 回填最近
  50 条,服务端推送实时插入新文章;点击行翻译标题,Ctrl+点击行打开原文
- **IPO 日历**:即将上市与近期上市公司列表(数据源 iposcoop,server 抓取)
- **经济日历**:Finviz Elite 经济事件表(当前周或日历所选周,时间本地化)
- **财报日历**:Finviz Elite 财报表(按日期选择,实际值/超幅度等着色,仅日期列)
- **图表**:纯自定义 K 线(蜡烛+成交量+十字光标+最新价线),11 档周期下拉,
  标的与周期持久化;K 线历史数据源(Alpaca/Finviz)在设置窗口统一调整;
  日线/周/月实时聚合,分钟周期由分钟推送聚合
- **股票筛选器**:Finviz 预设导出表格,可切 K 线视图——虚拟滚动列表按需渲染
  并拉取每个 Ticker 的图表(需预设包含 Ticker 列);K 线历史数据源
  (Alpaca/Finviz)与筛选器图表周期在设置窗口统一调整
- **单票行情**:Bid/Ask 双表(价格/数量/MPID),实时 Top of Book
- **逐笔成交**:单标的成交流水(价格/数量/MPID/时间,最新在前)
- **搜索**:全局面板内代码联想对话框(键盘 ↑↓/Enter 导航,确认即接入对应功能)
- **翻译**:对话框内中英互译(来源语言/目标语言选择持久化)
- **消息中心**:状态栏左侧实时滚动最新消息,点击查看全部历史(支持清空)
- **设置窗口**:通用(界面语言/主题配色,含行情涨跌色;图表:K 线历史数据源
  Alpaca/Finviz 与筛选器图表周期,即时生效)、服务器(服务器地址/代理/TLS/
  连接,连接时输动态码)、市场筛选器、小时钟、日志(按天查看)
- **ETF 联价器**:独立小窗口,在对话框里设好指数/ETF 的 Symbol、ETF 倍数与多空方向、
  开盘价(手动设置)与指数/多空偏移值;窗口内仅订阅 Quote 数据显示两个 Symbol 的实时
  Bid/Ask,以及对应 ETF Bid/Ask 算出的两个破点价格(两偏移共同叠加到算出的指数价);
  可多开,每个窗口记住自己的参数与位置

## 架构一览

```
┌────────────────────────────────────────────────────────┐
│  client (GPUI Kit)                                     │
│  ┌──────────────┐        ┌──────────────────────────┐  │
│  │ AppState     │        │ Hub(订阅聚合中枢)          │  │
│  │ Global 状态   │        │ 按订阅者并集去重/重连重放    │  │
│  └──────┬───────┘        └────────────┬─────────────┘  │
│         │ ServerClient(RPC + 推送广播)  │ broadcast 分发   │
│  ┌──────▼──────────┐                   │                │
│  │ panels/widgets  │◄──────────────────┘                │
│  └─────────────────┘                                    │
└───────────────────────┬────────────────────────────────┘
                        │ 一条 TCP(postcard 帧,TLS 可选)
┌───────────────────────▼────────────────────────────────┐
│  server(VPS)                                           │
│  上游:AnySDK → Alpaca 股票/新闻 WS + REST、Finviz Elite   │
│  本地:futunn 搜索 · DeepSeek 翻译 · iposcoop IPO         │
│  凭据(Alpaca/Finviz/DeepSeek)只存在服务端配置文件          │
└────────────────────────────────────────────────────────┘
```

- **protocol**:线上唯一契约(`[u32 LE 长度][postcard Frame]`):
  Hello/Welcome 认证对时、Ping/Pong 心跳、Subscribe/Unsubscribe 订阅协商
  (symbol 名,服务端 intern)、Quote/Trade/Bar/News 推送、RPC 请求-响应
  (bars 带翻页进度帧)
- **Hub**(client):应用级唯一连接的聚合层;多面板订阅同一 symbol 自动
  去重,断线由 ServerClient 按指数退避(1s→60s 封顶)自动重连、hub 重放订阅;
  连接状态/成败消息直达消息中心
- **server**:per-client 意愿 → 上游并集(引用计数);推送帧对 client
  的 `stream_dispatch` 级联保持 anysdk 消息形状,UI 侧零感知

## AI 协作

本项目为 AI 编码助手维护了 skill(`.agents/skills/`),涉及对应领域时**必读**:

| Skill | 覆盖 |
|---|---|
| `anysdk` | Alpaca/Finviz SDK 用法、端点/流规范、实测坑位(server 侧上游对接) |
| `gpui-kit` | GPUI Kit 框架的组件/GPUI 机制权威指南 |
| `gpui-kit-design-guides` | 界面设计规范 |
| `zensidus-client` | **本项目 client 代码**:窗口/面板/对话框系统、Hub、设置持久化、实测陷阱 |
| `zensidus-server` | **本项目 server 代码**:线协议契约、会话/订阅聚合/RPC、server.toml、部署(install-server.sh + systemd) |

## 开发

```bash
cargo build --workspace      # 全量构建
cargo run -p client             # 运行桌面客户端
cargo clippy --workspace     # 静态检查
```

要求:Rust 1.85+(edition 2024),Windows(已验证);server 另见
[crates/server/README.md](crates/server/README.md)(Linux/systemd/Nginx TLS)。

## License

[MIT](./LICENSE) © 2026 ZZHENJIE

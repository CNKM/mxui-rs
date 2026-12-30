# MXUI·RS

简体中文 | [English](README.en.md)

MAME 的 GUI 外壳：单文件 `mxui-rs.exe`，打开就能浏览、搜索、筛选几万台 MAME 机台，看图集和资料，校验 ROM，改 `mame.ini`，一键启动游戏。

> **说明**
> - MXUI·RS 只是 MAME 的 GUI 外壳，本身不包含 MAME，也不提供任何游戏 ROM、BIOS 或图集资源。
> - 它面向已经能顺畅使用 MAME 的用户：先把 MAME 本身跑通（`mame.exe` 能正常进游戏），再把这个 GUI 接上去。
> - 游戏 ROM 请自行准备——网上整合包到处都有，自行处理。

![首页：随机精选 + 机台列表](docs/screenshots/01-home.png)

## 特性

- **机台库**：首次启动选择 MAME 目录后自动扫描 `mame.exe -listxml` 建库（5 万多台机台），之后启动秒开。
- **首次启动引导**：自动探测 MAME 目录，找不到时弹窗选择——目录选择器给含 mame.exe 的文件夹加 MAME 标记，选错目录会直接提示；建库各阶段（读取机台列表 / 写入数据库 / DAT 资料 / 索引 ROM 压缩包 / 校验 ROM）都有数字进度，失败时显示原因并可「重试」或「打开设置」。
- **浏览与搜索**：列表 / 封面网格两种视图（虚拟滚动）；搜索支持中文名、英文名、ROM 名、厂商和拼音首字母（`三国战纪` → `sgzj`）。
- **筛选文件夹**：左侧栏游戏库（全部 / 收藏 / 可运行 / 缺 ROM）、机台类型、模拟状态、特性、原版克隆、厂商、年份、玩家数、显示、分辨率、刷新率、声道、控制器、CPU，以及自定义 `folders/*.ini`；分类默认折叠，点箭头展开。
- **详情与图集**：右侧详情面板看图集（封面 / 标题 / 截图 / 框体 / 海报 / 控制面板…）、概览、资料（history / mameinfo / command / gameinit / story…）、ROM 校验结果与机台参数；图集可点开大图，灯箱里可「复制图片」。
- **随机精选**：顶部卡片随机抽一台（搜索时从结果里抽），「好玩度」用 👍 / 👎 调节（-10 ~ 10），分数越高越容易被抽到；点卡片进入详情。
- **启动游戏**：一键启动 MAME，自动带上 `-rompath`；高级启动支持存档 / 录像 / 回放 / 输出目录、软件项和附加参数；启动后把游戏窗口带到最前。
- **mame.ini 可视化编辑**：318 项中文说明，按「常用 / 显示 / 音频 / 输入 / 路径 / 系统 / 全部」分类，可搜索，保存前自动备份。
- **ROM 校验**：按 merge / cloneof / romof 规则校验 rompath 下的 zip，统计可运行、ROM 完整、缺 ROM、坏 ROM、CHD；校验中窗口不能关闭，完成后显示结果并刷新列表。
- **收藏**：每条游戏行和网格卡上有一颗五角星，点亮即收藏，再点取消（不改变选中项，也不触发启动）；收藏夹可筛选。
- **IPS 补丁**：详情页「✦」打开补丁弹窗——显示 ROM 文件与补丁目录（点路径即复制），可选本地 .ips 文件导入并应用、一键还原原版；`ips/<machine>/*.ips`、`ips/<machine>.dat` 自动生成补丁包，下次启动生效（也可直接「立即启动」）。
- **自动更新**：启动后在后台检查 GitHub 新版本，有新版弹出提示，一键下载（多线程分片）→ 替换 → 重启；「设置 → 关于」版本号后面有徽章，点一下也能更新。
- **界面语言**：设置 → 常规 → 语言 可选 中文 / English，保存后立即生效（界面与后端提示一起切换）。语言文件是 `data\lang\zh.json` 与 `en.json`（中文原文 → 译文），可直接编辑，下次启动生效；缺失的键自动回退到内置默认。
- **游戏名称列表**：设置 → 常规 → 游戏名称列表 可选任意语言的名称表（如 `mame_cn.lst`），选中后复制到 MAME 目录并写入 `ui.ini` 的 `system_names`（MAME 启动即显示该名称）；清空恢复 MAME 内置名称。改名称列表只重导名称表本身（带进度弹窗），不重导 DAT。
- **界面**：暗色极光主题（Aurora / Ember / Matrix 可切）；无系统边框的原生窗口（顶栏即标题栏，右上角自绘最小化 / 最大化 / 关闭），直角窗口 + 1px 主题渐变描边；单实例，重复启动只把已有窗口带到最前。

## 界面

| 封面网格 | 详情面板 |
| --- | --- |
| ![封面网格](docs/screenshots/02-grid.png) | ![详情面板](docs/screenshots/03-detail.png) |

| 设置 | MAME 选项 | 校验 ROM |
| --- | --- | --- |
| ![设置](docs/screenshots/04-settings.png) | ![MAME 选项](docs/screenshots/05-mame-ini.png) | ![校验 ROM](docs/screenshots/06-audit.png) |

## 运行

```powershell
# 直接运行（首次启动弹窗选择 MAME 目录，随后自动扫描建库）
mxui-rs.exe

# 指定 MAME 目录 / 端口 / 强制重建索引
mxui-rs.exe --mame "G:\Game\Emue\Mame" --port 17890
mxui-rs.exe --rebuild
mxui-rs.exe --no-open         # 只起本地服务，不打开窗口
```

- 数据目录：`<exe 所在目录>\data\`（`config.json`、`mxui.db`、`WEB\`），便携式；删掉 `data\` 即完全重置；环境变量 `MXUI_RS_DIR` 可覆盖。
- MAME 目录：`--mame` 参数 → 配置 → exe 所在目录及父目录 → `%MAME_DIR%` → PATH 中含 `mame.exe` 的目录；都没有时弹窗选择。
- 窗口默认 1500×940 居中，关闭时记住位置、大小与最大化状态。
- 需要系统自带的 Microsoft Edge WebView2 Runtime（Win11 和新版 Win10 默认已有）；缺少时退回默认浏览器打开同一地址。

## 技术细节

> 只关心怎么用的话，上面的内容就够了。

### 架构

```
src/
  main.rs      启动参数、单实例检测、HTTP 服务线程、窗口外壳接线
  state.rs     AppState、进度（Progress）
  library.rs   -listxml 导入、DAT 导入、ROM 校验调度、后台建库任务
  shell.rs     WebView2 原生窗口（tao + wry，用户数据目录 data\WEB）、游戏窗口置前、单实例唤出窗口
  update.rs    GitHub 最新版本检查（WinHTTP）、Range 分片多线程下载、替换 exe 并自动重启
  config.rs    配置（<exe>\data\config.json）与 MAME 目录探测
  i18n.rs      界面语言：内嵌语言文件、写出 data\lang、读取用户覆盖、/api/lang.js 脚本
  pinyin.rs    汉字 → 拼音首字母表（供中文拼音搜索）
  mameini.rs   mame.ini 解析/保存（保留注释与分区）
  listxml.rs   mame -listxml 流式解析（quick-xml）→ Machine 结构
  db.rs        SQLite schema、机台导入、查询（文件夹/筛选/排序/分页）、详情、DAT 表、收藏、好玩度
  dats.rs      mameinfo/command/gameinit/story/sysinfo/history.xml/scores3.htm/mame_cn.lst 解析
  art.rs       图片/视频 zip 索引与读取
  audit.rs     rompath zip 中央目录索引 + CRC 校验（merge/clone/romof/CHD/samples）
  run.rs       MAME 启动参数构造、进程管理、IPS 补丁应用、游戏窗口置前
  api.rs       HTTP API（axum）与静态资源（rust-embed 内嵌 web/）、仅本机来源校验
web/
  index.html   页面骨架
  styles.css   界面样式
  ui_kit.js    自定义表单控件（下拉/数字/开关/路径）
  ini_meta.js  mame.ini 318 项的类型与中文说明
  ini_tab.js   MAME 选项页（分类页签、搜索、草稿保存）与目录选择器
  boot.js      启动等待窗与首次使用引导（选择 MAME 目录、失败原因与重试）
  i18n.js      前端翻译（window.T / applyI18n，字典来自 /api/lang.js）
  update_ui.js 自动更新界面（启动检查、更新弹窗、关于页版本徽章）
lang/
  zh.json / en.json        界面语言文件（中文原文 → 译文），构建时内嵌进 exe
  app.js       前端逻辑（虚拟滚动、文件夹树、详情、设置、IPS/高级启动）
assets/
  icon.ico / icon_128.rgba   程序图标
build.rs      嵌入 exe 图标资源（winresource）
docs/
  screenshots/             README 截图
```

- **技术栈**：Rust 后端（axum + SQLite，rusqlite bundled）+ WebView2 原生窗口（wry + tao），前端是内嵌进 exe 的 HTML/CSS/JS（rust-embed）。
- **窗口**：去掉系统标题栏、边框与投影（WS_POPUP + 透明窗口），页面顶栏即标题栏（拖动 / 双击最大化），右上角自绘最小化 / 最大化(还原) / 关闭按钮经 WebView2 IPC 控制窗口，四边仍可拖动缩放；四周一圈 1px 主题渐变描边（`body.has-ipc::after`，左上青 → 右下紫）+ 1px 暗色内描边与柔和内阴影；面板距窗口边 4–6px、面板圆角 12px（列表 / 卡片 9px，小控件 7px）。调试时可用环境变量 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 通过 DevTools 协议检查页面。
- **只监听本机**：HTTP 服务只绑 `127.0.0.1`，并拒绝非本机 Host / 外站 Origin 的请求。
- **性能**：ROM 压缩包索引直接读中央目录并与 listxml / DAT 导入并行；全量重建批量写入（关闭 WAL/fsync、256MB 页缓存）；DAT 按主键排序写入；ROM 校验零拷贝反序列化；SQLite 开启 `mmap_size=512MB` + 大页缓存；文件夹计数单遍扫描聚合 + 后台预热；美术 zip 索引后台预热；前端首屏取 300 条并预取两屏，分页带 `total` 跳过重复 `COUNT(*)`。 图集索引按需构建（建库完成后再单线程预热，10 分钟空闲自动淘汰）；列表分页只按本页机台名查询游玩次数 / 好玩度；随机精选为单遍流式加权抽样；前端行缓存只保留可视窗口附近的行；建库为流式解析并分块写入临时表后原子换表，ROM 校验按批读写，SQLite 页缓存与 mmap 上限按用途分开设置。
- **资料 DAT**：`mameinfo.dat`、`messinfo.dat`、`command.dat`、`gameinit.dat`、`story.dat`、`sysinfo.dat`、`history.xml`、`scores3.htm` 自动导入；按文件签名增量重建。游戏名称列表（`mame_cn.lst` 等，GBK/UTF‑8）单独导入，见设置 → 常规 → 游戏名称列表。
- **图片/视频**：`icons/icons.zip`（`<romset>.ico`）、`snap/snap.zip`、`titles/titles.zip`、`snap/<romset>/0000.png` 及 `flyer/cabinet/marquee/cpanel/pcb/cover/end/boss/logo/score/versus/gameover/select/artpreview/howto/video` 目录；zip 内存索引 + 按需读取。

### 构建

```powershell
# 需要 Rust (stable, msvc) + VS Build Tools（rusqlite bundled 需要 cl.exe）
cargo build --release
# 产物：target\release\mxui-rs.exe（Web 前端通过 rust-embed 内嵌，单文件可执行）
```

debug 构建与 release 一样是 Windows GUI 子系统，不弹控制台窗口；前端文件在 debug 构建下从磁盘 `web\` 读取，改样式/脚本不必重编。

### 数据与写入位置

| 位置 | 何时写 |
| --- | --- |
| `<exe>\data\config.json` | 启动时（首次/配置变化）、保存设置、收藏/上次运行机台 |
| `<exe>\data\mxui.db`（+ `-wal`/`-shm` 临时文件） | 导入机台/DAT、ROM 校验结果、收藏、游玩次数、好玩度 |
| `<exe>\data\lang\zh.json`、`en.json` | 首次启动写出默认语言文件（已存在则不覆盖，可自行修改） |
| `<exe>\data\WEB\` | WebView2 用户数据目录（缓存/GPU 缓存等，首次开窗自动生成） |
| `<mame_dir>\mame.ini`（另备份 `mame.ini.mxui-rs.bak`） | 仅在设置 → MAME 选项里点「保存设置」时 |
| `<mame_dir>\ui.ini`（另备份 `ui.ini.mxui-rs.bak`） | 仅在设置 → 常规 → 游戏名称列表 变化时，只改 `system_names` 一行 |
| `<mame_dir>\ipscache\roms\<romset>.zip`、`ipscache\cfg\` | 仅在应用 IPS 补丁时 |

除此之外程序只读；MAME 进程自身会按其 `mame.ini` 写 cfg/nvram/snap 等目录。

SQLite 表：`machines`（机台一行一记录：名称/中英文名/年份/厂商/来源/类型/驱动状态/显示/ROM 统计/校验结果/`detail` JSON）、`dats(romset, kind, body)`（mameinfo / command / gameinit / story / sysinfo / history / scores）、`sw_history(list, name, body)`、`favorites(name, added_at)`、`cn(name, loc)`、`plays(name, count, last_at)`、`rating(name, score)`、`meta(k, v)`。

### HTTP API

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/lang.js` | 当前界面语言字典（`window.__LANG = {code, dict}`） |
| GET | `/api/state` | 全局状态：配置、构建号、机台数、进度、运行中进程、上次退出 |
| GET | `/api/games?folder=&q=&mt=&rt=&ds=&ct=&me=&st=&chd=&sort=&asc=&offset=&limit=` | 分页查询（带 `total`） |
| GET | `/api/game/{name}` | 机台详情（含 ROM/CHD/设备/显示/校验） |
| GET | `/api/game/{name}/info` | 资料文本（history/mameinfo/command/…） |
| GET | `/api/game/{name}/art` | 可用图集种类与数量 |
| GET | `/api/art/{kind}/{name}[/{idx}]` | 图片/视频字节 |
| GET | `/api/folders` | 文件夹树（含计数、收藏名单） |
| POST | `/api/run` `{name, opts}` | 启动 MAME（累计游玩次数） |
| POST | `/api/stop` | 结束当前 MAME 进程 |
| POST | `/api/audit` | 重新校验 ROM |
| POST | `/api/retry` | 初始化失败后重试后台建库 |
| GET/POST | `/api/ini` | 读取 / 批量保存 mame.ini 选项 |
| GET | `/api/fs?path=&files=` | 目录浏览（目录 / 文件选择器用；`files` 为逗号分隔的扩展名过滤，如 `lst`） |
| GET/POST | `/api/settings` | 读取 / 保存配置 |
| POST | `/api/favorite` `{name, add}` | 收藏 / 取消 |
| POST | `/api/last-folder` `{folder}` | 记住当前浏览的文件夹（下次启动恢复） |
| GET | `/api/random?folder=&q=&mt=&rt=&ds=&ct=&me=&st=&chd=` | 随机机台（跟随当前文件夹 / 搜索 / 筛选，按好玩度加权，返回 `{name, score}`） |
| POST | `/api/random/rate` `{name, delta}` | 好玩度 ±1（clamp 到 -10..10） |
| GET | `/api/ips/{name}` / POST `/api/ips/apply` / POST `/api/ips/import?name=&filename=` / POST `/api/ips/clear` | IPS 补丁列表 / 应用 / 导入并应用（body 为 .ips 字节，上限 16 MB） / 还原原版 |
| GET | `/api/update` | 更新状态（当前/最新版本、说明、资源地址、下载进度） |
| POST | `/api/update/check` | 立即重新检查更新 |
| POST | `/api/update/apply` | 开始下载并替换重启 |
| GET | `/api/open-url?u=` | 用系统默认浏览器打开 https 链接（发布页） |

### 未覆盖 / 后续

- M1 播放器（依赖外部 `m1.exe`）未集成，仅保留字段说明。
- 软件列表（softwarelist）浏览：已保存 `softwarelists`/`slots`，尚未实现软件条目浏览与选择启动（高级启动可手工填软件名）。
- 视频预览（`video/` 目录 mp4）未做 Range 请求，前端暂未内嵌播放。
- 7z ROM 校验：当前只索引 `*.zip`。

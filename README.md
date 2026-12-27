# MXUI·RS

MAME 的 GUI 外壳：**Rust 后端（axum + SQLite）+ WebView2 原生窗口（wry/tao）**，单文件 `mxui-rs.exe`（Web 前端内嵌）。扫描 `mame.exe -listxml` 建库，浏览、搜索、筛选几万台机台，编辑 `mame.ini`，校验 ROM，一键启动游戏。

界面由**内嵌 WebView2 的原生窗口**承载（wry + tao，Windows 用系统自带的 Microsoft Edge WebView2 Runtime；无地址栏、无标签栏），**无系统边框**：顶栏即标题栏（按住空白处拖动、双击最大化 / 还原），右上角是自绘的最小化 / 最大化(还原) / 关闭按钮；窗口四角为直角（不做圆角裁剪，页面铺满整窗），四周一圈 1px 主题渐变描边（左上青 → 右下紫，呼应极光背景），四边仍可拖动缩放；任务栏 / Alt-Tab 图标取 exe 内嵌图标。WebView2 用户数据目录固定在 `<exe>\data\WEB`，exe 同级不会多出 `.WebView2` 文件夹。窗口默认 1500×940 居中，关闭时记住位置、大小与最大化状态；关闭窗口即退出进程。系统缺少 WebView2 Runtime 时退回默认浏览器打开同一地址。

![首页：随机精选 + 机台列表](docs/screenshots/01-home.png)

## 界面

| 封面网格（虚拟滚动） | 详情面板（图集 / 概览 / 资料 / ROM / 详情） |
| --- | --- |
| ![封面网格](docs/screenshots/02-grid.png) | ![详情面板](docs/screenshots/03-detail.png) |

| 设置（常规 / 路径 / MAME 选项 / 外观 / 关于） | MAME 选项（318 项，中文说明 + 分类页签） | 校验 ROM |
| --- | --- | --- |
| ![设置](docs/screenshots/04-settings.png) | ![MAME 选项](docs/screenshots/05-mame-ini.png) | ![校验 ROM](docs/screenshots/06-audit.png) |

- 暗色极光玻璃拟态主题（Aurora / Ember / Matrix 三套可切）、Hero 随机精选卡片、虚拟滚动列表与封面网格、详情抽屉、图集灯箱。
- 布局：左侧栏（游戏库 / 筛选树）可收起 / 展开（顶栏按钮），状态记入 `config.json`（`rail_collapsed`），下次启动保持；右侧上方是随机精选卡片（横跨整行），下方左边是游戏列表、右边是完整游戏详情。
- Hero 卡片的「好玩度」用大拇指调节（👎 N 👍，-10 ~ 10，默认 0，可为负）：分数越高随机精选越容易抽到它，越低越难（权重 `2^(分数/2)`）；每次启动游戏累计游玩次数。
- 列表工具栏一排：排序下拉框（名称 / 年份 / 厂商 / 好玩度 / 游玩次数 …，方向按字段自动）→ 搜索框 → 结果数；筛选统一在左侧栏（游戏库 / 筛选树）里选，搜索关键词以可清除的标签显示。
- 随机精选卡片：搜索时不再隐藏，改为从当前搜索结果里随机抽一台（「换一个」带色子图标，同样在结果里换）。
- 游戏行三行信息：中文名 + 英文名；ROM 名 · 类型标签（街机 / 家用机 / 系统 / 设备）· 年份 · 厂商 · 克隆自；分辨率与刷新率 · 驱动来源 · 即时存档 / 不可运行；右侧徽标（已玩、好玩度、驱动状态、ROM、CHD、采样、人数）。
- 页面禁用右键菜单（输入框内保留）；重复启动 exe 只把已有窗口带到最前，不再开第二个窗口。

## 特性

- **机台库**：后台运行 `mame.exe -listxml` 流式解析（quick-xml），一次性导入 SQLite（WAL），之后筛选 / 排序 / 分页 / 搜索全部走 SQL 索引；全量重建走批量写入（内存回滚日志、关闭 fsync、大页缓存），结束后恢复 WAL 并后台刷新统计，不再 `VACUUM`。
- **资料 DAT**：`mameinfo.dat`、`messinfo.dat`、`command.dat`、`gameinit.dat`、`story.dat`、`sysinfo.dat`、`history.xml`、`scores3.htm`、`mame_cn.lst`（中文名，GBK/UTF‑8）自动导入；按文件签名增量重建。
- **文件夹树**：全部 / 收藏 / 可运行 / 缺 ROM / 机台类型 / 模拟状态 / 特性 / 原版克隆 / 厂商 / 驱动来源 / 年份 / 玩家数 / 显示类型 / 分辨率 / 刷新率 / 声道 / 控制器 / CPU / 自定义 `folders/*.ini`。
- **筛选（左侧栏）**：机台类型、模拟状态（Good/Imperfect/Preliminary）、Runnable、原版/克隆、机械、采样、CHD，全部收进左侧筛选树（各分类默认折叠，点箭头展开），工具栏不再单独放筛选按钮。
- **图片/视频**：`icons/icons.zip`（`<romset>.ico`）、`snap/snap.zip`、`titles/titles.zip`、`snap/<romset>/0000.png` 及 `flyer/cabinet/marquee/cpanel/pcb/cover/end/boss/logo/score/versus/gameover/select/artpreview/howto/video` 目录；zip 内存索引 + 按需读取。
- **ROM 校验**：扫描 `rompath` 下所有 `*.zip` 中央目录（单次读取直接解析中央目录，ZIP64 回退 zip crate；索引在 listxml / DAT 导入期间并行完成），按 merge / cloneof / romof 规则校验 CRC，统计 `ROMs(好/坏/总)`、CHD、采样，得到「可运行」状态（多线程并发）。点「重新校验 ROM」弹出校验窗口：进度条在窗口里（校验中窗口不能关闭，无 ×、底部按钮为「校验中…」），完成后同一窗口显示校验结果，按钮变为「关闭」（可运行 N 台 / 共 M 台 · ROM 完整 x/y · 缺 ROM a 台 · 坏 ROM b 台 · CHD 完整），并自动刷新列表与文件夹计数。
- **启动 MAME**：`mame.exe <machine>`，自动拼接 `-rompath`（IPS 输出前置）、隐藏控制台窗口，启动后把游戏窗口带到最前；支持高级启动参数：`-state/-autosave/-record/-playback/-input_directory/-snapshot_directory/-nvram_directory/-mngwrite/-aviwrite/-wavwrite`、软件项、附加参数。
- **IPS 补丁**：`ips/<machine>/*.ips` 与 `ips/<machine>.dat`，生成 `ipscache/roms/<machine>.zip`，下次启动自动生效。
- **mame.ini 可视化编辑**：318 项按类型渲染（开关 / 数字 / 路径 / 文本 / 选择 / 多值）+ 中文说明，分「常用 / 显示 / 音频 / 输入 / 路径 / 系统 / 全部」页签，搜索匹配键名与说明；保存前备份 `mame.ini.mxui-rs.bak`；路径类选项带「浏览」目录选择器。
- **收藏**：存 SQLite，列表可筛「收藏」；每条游戏行与网格卡上都有一颗五角星，点亮即收藏，再点取消（不改变当前选中项，也不触发启动）。
- **自动更新**：启动后后台线程访问 GitHub 最新 Release（WinHTTP，系统 TLS/代理），有新版时弹出提示（立即更新 / 稍后 / 打开发布页）；「设置 → 关于」版本号后面有徽章——「最新版本」或「有新版 vX.Y.Z · 点击更新」，点徽章直接开始更新。下载用 Range 分片多线程（3–8 个连接，单线程兜底），校验大小与 PE 头后把旧 exe 改名、新 exe 就位并自动重启（新进程等旧进程释放端口再监听）。
- **只监听本机**：HTTP 服务只绑 `127.0.0.1`，并拒绝非本机 Host / 外站 Origin 的请求。

## 运行

```powershell
# 直接运行（首次启动弹窗选择 MAME 目录，随后自动扫描 mame.exe -listxml 自建数据库；界面在 WebView2 原生窗口打开）
mxui-rs.exe

# 指定 MAME 目录 / 端口 / 强制重建索引
mxui-rs.exe --mame "G:\Game\Emue\Mame" --port 17890
mxui-rs.exe --rebuild
mxui-rs.exe --no-open         # 只起本地服务，不打开窗口
```

- **窗口外壳**：wry + tao 创建原生窗口并内嵌系统 WebView2 视图（Windows 自带的 Microsoft Edge WebView2 Runtime），无地址栏/标签栏，标题 `MXUI·RS`；WebView2 用户数据目录固定为 `<exe>\data\WEB`。无系统边框：去掉系统标题栏、边框、DWM 强调色描边与系统投影（WS_POPUP + 透明窗口），页面顶栏即标题栏（拖动 / 双击最大化），右上角自绘最小化 / 最大化(还原) / 关闭按钮经 WebView2 IPC 控制窗口，四边仍可拖动缩放；窗口四角为直角（不做透明圆角裁剪，页面铺满整窗），四周一圈 1px 主题渐变描边（`body.has-ipc::after`，左上青 → 右下紫）+ 1px 暗色内描边与柔和内阴影；面板距窗口边 4–6px、面板圆角 12px（列表 / 卡片 9px，小控件 7px）；窗口默认 1500×940 逻辑像素居中，关闭时把位置与大小（逻辑像素）写入 `config.json` 的 `win_x/win_y/win_w/win_h`、最大化状态写入 `win_max`，下次启动直接恢复。重复启动 exe 时把已有窗口带到最前，不再开第二个窗口。调试时可用环境变量 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` 通过 DevTools 协议检查页面。系统缺少 WebView2 Runtime 时退回默认浏览器打开同一地址。
- **数据目录**：`<exe 所在目录>\data\`（`config.json`、`mxui.db`、`WEB\`（WebView2 用户数据目录）），便携式布局。`mxui.db` 首次启动时自建（扫描 `mame.exe -listxml` 导入 5 万多台机台，8 核机器约 20–40 秒，界面显示进度）；删掉 `data\` 即完全重置。环境变量 `MXUI_RS_DIR` 可覆盖目录。
- **图标**：`assets/icon.ico`（多尺寸）写进 exe 资源，`web/icon.png` 为前端 favicon/品牌标。
- **搜索**：名称 / 英文名 / 中文名 / 厂商，外加**中文拼音首字母**（如 `三国战纪` → `sgzj`）。
- **性能**：准备游戏库分段提速——ROM 压缩包索引直接读中央目录（4KB 尾读 + 目录区一次读取，I/O 线程加倍）并与 listxml / DAT 导入并行；全量重建批量写入（关闭 WAL/fsync、256MB 页缓存）；DAT 按主键排序写入；ROM 校验零拷贝反序列化；SQLite 开启 `mmap_size=512MB` + 大页缓存；文件夹计数单遍扫描聚合 + 后台预热；美术 zip 索引后台预热；前端首屏取 300 条并预取两屏，分页带 `total` 跳过重复 `COUNT(*)`。
- **MAME 目录**：只检查便携位置（`--mame` 参数 → 配置 → exe 所在目录及父目录 → `%MAME_DIR%` → PATH 中含 `mame.exe` 的目录）；都没有时界面弹窗「首次使用：请选择 MAME 目录」，保存后自动扫描建库。

## 构建

```powershell
# 需要 Rust (stable, msvc) + VS Build Tools（rusqlite bundled 需要 cl.exe）
cargo build --release
# 产物：target\release\mxui-rs.exe（Web 前端通过 rust-embed 内嵌，单文件可执行）
```

debug 构建与 release 一样是 Windows GUI 子系统，不弹控制台窗口；前端文件在 debug 构建下从磁盘 `web\` 读取，改样式/脚本不必重编。

## 架构

```
src/
  main.rs      启动参数、单实例检测、HTTP 服务线程、窗口外壳接线
  state.rs     AppState、进度（Progress）
  library.rs   -listxml 导入、DAT 导入、ROM 校验调度、后台建库任务
  shell.rs     WebView2 原生窗口（tao + wry，用户数据目录 data\WEB）、游戏窗口置前、单实例唤出窗口
  update.rs    GitHub 最新版本检查（WinHTTP）、Range 分片多线程下载、替换 exe 并自动重启
  config.rs    配置（<exe>\data\config.json）与 MAME 目录探测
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
  ui_kit.js    自定义表单控件（下拉/数字/开关/路径）与启动等待窗
  ini_meta.js  mame.ini 318 项的类型与中文说明
  ini_tab.js   MAME 选项页（分类页签、搜索、草稿保存）
  app.js       前端逻辑（虚拟滚动、文件夹树、详情、设置、IPS/高级启动）
assets/
  icon.ico / icon_128.rgba   程序图标
build.rs      嵌入 exe 图标资源（winresource）
docs/
  screenshots/             README 截图
```

### 写入位置

| 位置 | 何时写 |
| --- | --- |
| `<exe>\data\config.json` | 启动时（首次/配置变化）、保存设置、收藏/上次运行机台 |
| `<exe>\data\mxui.db`（+ `-wal`/`-shm` 临时文件） | 导入机台/DAT、ROM 校验结果、收藏、游玩次数、好玩度 |
| `<exe>\data\WEB\` | WebView2 用户数据目录（缓存/GPU 缓存等，首次开窗自动生成） |
| `<mame_dir>\mame.ini`（另备份 `mame.ini.mxui-rs.bak`） | 仅在设置 → MAME 选项里点「保存设置」时 |
| `<mame_dir>\ipscache\roms\<romset>.zip`、`ipscache\cfg\` | 仅在应用 IPS 补丁时 |

除此之外程序只读；MAME 进程自身会按其 `mame.ini` 写 cfg/nvram/snap 等目录。

### SQLite 表

- `machines`：机台一行一记录（名称/中英文名/年份/厂商/来源/类型/驱动状态/显示/ROM 统计/校验结果/`detail` JSON）。
- `dats(romset, kind, body)`：mameinfo / command / gameinit / story / sysinfo / history / scores。
- `sw_history(list, name, body)`：history.xml 软件条目。
- `favorites(name, added_at)`、`cn(name, loc)`、`plays(name, count, last_at)`、`rating(name, score)`、`meta(k, v)`。

### HTTP API

| 方法 | 路径 | 说明 |
| --- | --- | --- |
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
| GET/POST | `/api/ini` | 读取 / 批量保存 mame.ini 选项 |
| GET | `/api/fs?path=` | 目录浏览（目录选择器用） |
| GET/POST | `/api/settings` | 读取 / 保存配置 |
| POST | `/api/favorite` `{name, add}` | 收藏 / 取消 |
| GET | `/api/random?folder=&q=&mt=&rt=&ds=&ct=&me=&st=&chd=` | 随机机台（跟随当前文件夹 / 搜索 / 筛选，按好玩度加权，返回 `{name, score}`） |
| POST | `/api/random/rate` `{name, delta}` | 好玩度 ±1（clamp 到 -10..10） |
| GET | `/api/ips/{name}` / POST `/api/ips/apply` | IPS 补丁列表 / 应用 |
| GET | `/api/update` | 更新状态（当前/最新版本、说明、资源地址、下载进度） |
| POST | `/api/update/check` | 立即重新检查更新 |
| POST | `/api/update/apply` | 开始下载并替换重启 |
| GET | `/api/open-url?u=` | 用系统默认浏览器打开 https 链接（发布页） |

## 未覆盖 / 后续

- M1 播放器（依赖外部 `m1.exe`）未集成，仅保留字段说明。
- 软件列表（softwarelist）浏览：已保存 `softwarelists`/`slots`，尚未实现软件条目浏览与选择启动（高级启动可手工填软件名）。
- 视频预览（`video/` 目录 mp4）未做 Range 请求，前端暂未内嵌播放。
- 7z ROM 校验：当前只索引 `*.zip`。

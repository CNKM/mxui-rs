# MXUI·RS

MxUI v1.5.2（moonlg，Qt 5.7.1 静态编译的 MAME 前端）的现代复刻版：**Rust 后端（axum + SQLite）+ 浏览器前端**，2027 游戏化界面。

单文件可执行（`mxui-rs.exe`，Web 前端内嵌）：界面由**系统默认浏览器的应用窗口**承载（Chromium 系 `--app=URL`，无地址栏、无标签栏，用浏览器自己的档案；其它浏览器退回普通标签页），不内嵌 WebView、不在程序目录写任何浏览器文件。

![首页：随机精选 + 机台列表](docs/screenshots/01-home.png)

## 界面

| 封面网格（虚拟滚动） | 详情面板（图集 / 概览 / 资料 / ROM / 详情） |
| --- | --- |
| ![封面网格](docs/screenshots/02-grid.png) | ![详情面板](docs/screenshots/03-detail.png) |

| 设置（常规 / 路径 / MAME 选项 / 外观） | MAME 选项（318 项，中文说明 + 分类页签） | 筛选 |
| --- | --- | --- |
| ![设置](docs/screenshots/04-settings.png) | ![MAME 选项](docs/screenshots/05-mame-ini.png) | ![筛选](docs/screenshots/06-filters.png) |

- 极光玻璃拟态暗色主题（Aurora / Ember / Matrix 三套主题可切）、Hero 随机精选卡片、虚拟滚动列表与封面网格、详情抽屉、图集灯箱。
- 首页 Hero 卡片的「好玩度」用大拇指调节（👎 N 👍，-10 ~ 10，默认 0，可为负）：分数越高随机精选越容易抽到它，越低越难（权重 `2^(分数/2)`：每 +2 分翻倍，每 −2 分减半）；每次启动游戏累计游玩次数。
- 列表工具栏一排：排序下拉框（按名称 / 年份 / 厂商 / 好玩度 / 游玩次数 …，方向按字段自动）→ 结果数 → 筛选 → 统计胶囊（累计游玩、平均好玩度 · 已评台数）。
- 页面禁用浏览器右键菜单（输入框内保留），关闭应用窗口即退出进程；重复启动 exe 只会唤出已有实例的窗口，不再开第二个窗口。

## 特性

- **机台库**：后台运行 `mame.exe -listxml` 流式解析（quick-xml），一次性导入 SQLite（WAL），之后筛选 / 排序 / 分页 / 搜索全部走 SQL 索引。建库完成后自动 `VACUUM` + `PRAGMA optimize`。
- **资料 DAT**：`mameinfo.dat`、`messinfo.dat`、`command.dat`、`gameinit.dat`、`story.dat`、`sysinfo.dat`、`history.xml`（Arcade History）、`scores3.htm`（MARP 高分）、`mame_cn.lst`（中文名，GBK/UTF‑8）自动导入；按文件签名增量重建。
- **文件夹树**：全部 / 收藏 / 可运行 / 缺 ROM / 机台类型 / 模拟状态 / 特性 / 原版克隆 / 厂商 / 驱动来源 / 年份 / 玩家数 / 显示类型 / 分辨率 / 刷新率 / 声道 / 控制器 / CPU / 自定义 `folders/*.ini`。
- **筛选**：机台类型、模拟状态（Good/Imperfect/Preliminary）、Runnable、原版/克隆、机械、采样、CHD（位掩码，与 MxUI 的 `filter_*` 语义一致）。
- **图片/视频**：沿用 MxUI 约定：`icons/icons.zip`（`<romset>.ico`）、`snap/snap.zip`、`titles/titles.zip`、`snap/<romset>/0000.png` 及 `flyer/cabinet/marquee/cpanel/pcb/cover/end/boss/logo/score/versus/gameover/select/artpreview/howto/video` 目录；zip 内存索引 + 按需读取。
- **ROM 审计**：扫描 `rompath` 下所有 `*.zip` 中央目录，按 merge / cloneof / romof 规则校验 CRC，统计 `ROMs(好/坏/总)`、CHD、采样，得到「可运行」状态（多线程并发）。
- **启动 MAME**：`mame.exe <machine>`，自动拼接 `-rompath`（IPS 输出前置）、隐藏控制台窗口（CREATE_NO_WINDOW），启动后把游戏窗口带到最前；支持高级启动参数：`-state/-autosave/-record/-playback/-input_directory/-snapshot_directory/-nvram_directory/-mngwrite/-aviwrite/-wavwrite`、软件项、附加参数。
- **IPS 补丁**：`ips/<machine>/*.ips` 与 `ips/<machine>.dat`，生成 `ipscache/roms/<machine>.zip`，下次启动自动生效。
- **mame.ini 可视化编辑**：318 项按类型渲染（开关 / 数字 / 路径 / 文本 / 选择 / 多值）+ 中文说明，分「常用 / 显示 / 音频 / 输入 / 路径 / 系统 / 全部」页签，搜索匹配键名与说明；保存前备份 `mame.ini.mxui-rs.bak`。路径类选项带「浏览」目录选择器。
- **导出**：`lst`（纯 ROM 名）、`loc`（ROM 名 + 中文名）、`dat`（ClrMamePro XML）。
- **收藏**：首次启动导入 MxUI 的 `.MxUI/Favorite.ini`，之后存 SQLite。
- **只监听本机**：HTTP 服务只绑 `127.0.0.1`，并拒绝非本机 Host / 外站 Origin 的请求（防 DNS rebinding / 跨站访问本地接口）。

## 运行

```powershell
# 直接运行（首次启动弹窗选择 MAME 目录，随后自动扫描 mame.exe -listxml 自建数据库；界面在系统默认浏览器应用窗口打开）
mxui-rs.exe

# 指定 MAME 目录 / 端口 / 强制重建索引
mxui-rs.exe --mame "G:\Game\Emue\Mame" --port 17890
mxui-rs.exe --rebuild
mxui-rs.exe --print-browser   # 打印探测到的默认浏览器（含是否 Chromium）后退出
mxui-rs.exe --no-open         # 只起本地服务，不打开窗口
```

- 界面外壳只有一种：系统默认浏览器应用窗口。Windows 从注册表 `HKCU\...\UrlAssociations\http\UserChoice` → `ProgId` → `HKCR\<ProgId>\shell\open\command` 解析 exe（兜底 `App Paths`）；Linux 用 `xdg-settings get default-web-browser` → `.desktop` 的 `Exec=`（兜底 `$BROWSER`、`PATH`）。Chromium 系（Edge / Chrome / Brave / Vivaldi …）以 `--app=URL` 打开无地址栏窗口（用浏览器自己的档案），出现后居中为 1500×940 逻辑尺寸；Firefox 等退回普通标签页。窗口关闭后进程退出。`MXUI_BROWSER=<exe>` 可覆盖探测结果。
- 数据目录：`<exe 所在目录>\data\`（`config.json`、`mxui.db`），便携式布局。**`mxui.db` 由程序首次启动时自己建立**（扫描 `mame.exe -listxml` 导入 5 万多台机台，约 2–3 分钟，界面显示进度），不需要也不要复制别人的数据库；删掉 `data\` 即完全重置。环境变量 `MXUI_RS_DIR` 可覆盖目录。
- 程序图标：`assets/icon.ico`（16/24/32/48/64/128/256 多尺寸）、`web/icon.png`（256²，内嵌前端 favicon/品牌标）；`build.rs` 用 `winresource` 把 `icon.ico` 写进 exe 资源。
- 搜索：名称 / 英文名 / 中文名 / 厂商，外加**中文拼音首字母**（`machines.py` 列，由 `src/pinyin.rs` 的汉字首字母表在导入时生成，如 `三国战纪` → `sgzj`；旧库启动时自动 `ALTER TABLE` 并回填）。
- 性能：SQLite 连接开启 `mmap_size=512MB` + 大页缓存；文件夹计数为单遍扫描聚合 + 后台预热；美术 zip 索引启动后在后台线程预热；前端首屏取 300 条并预取两屏，后续分页带 `total` 跳过重复 `COUNT(*)`。
- MAME 目录：**首次启动不猜路径**——只检查便携位置（`--mame` 参数 → 配置 → exe 所在目录及父目录 → `%MAME_DIR%` → PATH 中含 `mame.exe` 的目录）；都没有时界面弹窗「首次使用：请选择 MAME 目录」，由用户指定包含 `mame.exe` / `mame.ini` / `roms` 的文件夹，保存后自动扫描建库。

## 构建

```powershell
# 需要 Rust (stable, msvc) + VS Build Tools（rusqlite bundled 需要 cl.exe）
cargo build --release
# 产物：target\release\mxui-rs.exe（Web 前端通过 rust-embed 内嵌，单文件可执行）
```

debug 构建（`cargo build`）与 release 一样是 Windows GUI 子系统，不弹控制台窗口；控制台输出仍可被父终端继承。前端文件在 debug 构建下从磁盘 `web\` 读取，改样式/脚本不必重编。

## 架构

```
src/
  main.rs      启动、AppState、后台任务（-listxml 导入 / DAT 导入 / 审计）、单实例检测
  config.rs    配置（<exe>\data\config.json，旧 APPDATA 自动迁移）与 MAME 目录探测
  pinyin.rs    汉字 → 拼音首字母表（pypinyin 生成，供中文拼音搜索）
  mameini.rs   mame.ini 解析/保存（保留注释与分区）
  listxml.rs   mame -listxml 流式解析（quick-xml）→ Machine 结构
  db.rs        SQLite schema、机台导入、查询（文件夹/筛选/排序/分页）、详情、DAT 表、收藏、好玩度
  dats.rs      mameinfo/command/gameinit/story/sysinfo/history.xml/scores3.htm/mame_cn.lst 解析
  art.rs       图片/视频 zip 索引与读取（icons/snap/titles/... 目录 + zip）
  audit.rs     rompath zip 中央目录索引 + CRC 审计（merge/clone/romof/CHD/samples）
  run.rs       MAME 启动参数构造、进程管理、IPS 补丁应用、游戏窗口置前
  browser.rs   默认浏览器探测、--app 应用窗口打开、居中、窗口枚举/置前
  api.rs       HTTP API（axum）与静态资源（rust-embed 内嵌 web/）、仅本机来源校验
web/
  index.html   页面骨架
  styles.css   2027 设计系统
  ui_kit.js    自定义表单控件（下拉/数字/开关/路径）与启动等待窗
  ini_meta.js  mame.ini 318 项的类型与中文说明
  ini_tab.js   MAME 选项页（分类页签、搜索、草稿保存）
  app.js       前端逻辑（虚拟滚动、文件夹树、详情、设置、IPS/导出/高级启动）
assets/
  icon.ico / icon_128.rgba   程序图标（exe 资源）
build.rs      嵌入 exe 图标资源（winresource）
docs/
  screenshots/             README 截图
```

### 写入位置（便携性审计）

| 位置 | 何时写 |
| --- | --- |
| `<exe>\data\config.json` | 启动时（首次/配置变化）、保存设置、收藏/上次运行机台 |
| `<exe>\data\mxui.db`（+ `-wal`/`-shm` 临时文件） | 导入机台/DAT、审计结果、收藏、游玩次数、好玩度、拼音列迁移 |
| `<mame_dir>\mame.ini`（另备份 `mame.ini.mxui-rs.bak`） | 仅在设置里“保存到 mame.ini”时 |
| `<mame_dir>\ipscache\roms\<romset>.zip`、`ipscache\cfg\` | 仅在应用 IPS 补丁时 |

除此之外程序只读；MAME 进程自身会按其 `mame.ini` 写 cfg/nvram/snap 等目录。

### SQLite 表

- `machines`：机台一行一记录（名称/中英文名/年份/厂商/来源/类型/驱动状态/显示/ROM 统计/审计结果/`detail` JSON）。
- `dats(romset, kind, body)`：mameinfo / command / gameinit / story / sysinfo / history / scores。
- `sw_history(list, name, body)`：history.xml 软件条目。
- `favorites(name, added_at)`、`cn(name, loc)`、`plays(name, count, last_at)`、`rating(name, score)`、`meta(k, v)`。

### HTTP API

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/state` | 全局状态：配置、构建号、机台数、进度、运行中进程、上次退出 |
| GET | `/api/games?folder=&q=&mt=&rt=&ds=&ct=&me=&st=&chd=&sort=&asc=&offset=&limit=` | 分页查询（带 `total`） |
| GET | `/api/game/{name}` | 机台详情（含 ROM/CHD/设备/显示/审计） |
| GET | `/api/game/{name}/info` | 资料文本（history/mameinfo/command/…） |
| GET | `/api/game/{name}/art` | 可用图集种类与数量 |
| GET | `/api/art/{kind}/{name}[/{idx}]` | 图片/视频字节 |
| GET | `/api/folders` | 文件夹树（含计数、收藏名单） |
| POST | `/api/run` `{name, opts}` | 启动 MAME（累计游玩次数） |
| POST | `/api/stop` | 结束当前 MAME 进程 |
| POST | `/api/audit` | 重新审计 ROM |
| GET/POST | `/api/ini` | 读取 / 批量保存 mame.ini 选项 |
| GET | `/api/fs?path=` | 目录浏览（目录选择器用） |
| GET/POST | `/api/settings` | 读取 / 保存配置 |
| POST | `/api/favorite` `{name, add}` | 收藏 / 取消 |
| GET | `/api/random?folder=` | 随机机台（Hero 卡片，按好玩度加权，返回 `{name, score}`） |
| POST | `/api/random/rate` `{name, delta}` | 好玩度 ±1（clamp 到 -10..10） |
| GET | `/api/export?...&asc=lst\|loc\|dat` | 导出列表 |
| GET | `/api/ips/{name}` / POST `/api/ips/apply` | IPS 补丁列表 / 应用 |

## 与 MxUI 的对应关系

| MxUI | mxui-rs |
| --- | --- |
| `.MxUI/MxUI.ini` | `<exe>\data\config.json` |
| `.MxUI/mameinfo.cache`（自研二进制） | SQLite `machines` 表 |
| `data/history.db`（SQLite 索引） | SQLite `dats` / `sw_history` 表（同一文件 `mxui.db`） |
| `.MxUI/Favorite.ini` | 首次导入 → `favorites` 表 |
| `folders/*.ini` | 直接读取显示为「自定义文件夹」 |
| `mame -listxml` 解析 | 同样 `-listxml` 流式解析（quick-xml） |
| Qt 5.7.1 桌面 UI | 系统默认浏览器应用窗口承载 Web UI（2027 设计） |

## 未覆盖 / 后续

- M1 播放器（依赖外部 `m1.exe`）未集成，仅保留字段说明。
- 软件列表（softwarelist）浏览：`mame -listxml` 中已保存 `softwarelists`/`slots`，但尚未实现软件条目浏览与选择启动（高级启动可手工填软件名）。
- 视频预览（`video/` 目录 mp4）未做 Range 请求，前端暂未内嵌播放。
- 7z ROM 审计：当前只索引 `*.zip`（本机 roms 目录全为 zip，未受影响）。

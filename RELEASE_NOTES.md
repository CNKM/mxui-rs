# MXUI·RS v1.0.9

MxUI（moonlg，Qt 5.7.1 静态编译，v1.5.2）的 Rust + 浏览器前端复刻版。
单文件可执行：Rust 后端（axum + SQLite）+ 系统默认浏览器应用窗口承载界面。

## v1.0.9 变更（相对 v1.0.8）

- **只保留一条外壳路线**：彻底删除内嵌 WebView2 / wry / tao / 自绘无边框标题栏 / 圆角（corners.rs）相关代码与依赖，exe 从 6.09 MB 降到 5.37 MB；不再有 `--webview`、`--app`、`--browser` 开关，界面一律由系统默认浏览器的应用窗口打开（Chromium `--app=URL`，非 Chromium 退回普通标签页）。
- 应用窗口关闭后进程自动退出（不再后台常驻）。
- `mxui.db` 由程序首次启动时自建（扫描 `mame.exe -listxml`，约 2–3 分钟，界面显示进度），不需要复制数据库；发布目录里只有 `mxui-rs.exe` 一个文件，不再附带 README / RELEASE_NOTES / docs。
- 建库（listxml + DAT + 审计）完成后**自动整理数据库**：`VACUUM` + `PRAGMA optimize` + `PRAGMA wal_checkpoint(TRUNCATE)`，无需用户操作。
- **MAME 目录不再写死**：去掉 `G:\Game\Emue\Mame`、`C:\MAME`、`D:\MAME`、`E:\MAME` 等固定猜测路径，只保留 `--mame` / 配置 / exe 所在目录及父目录 / `%MAME_DIR%` / `PATH`；都没有时首次启动弹窗「首次使用：请选择 MAME 目录」，可直接打开目录选择器并保存。
- **路径类配置可浏览选择**：`mame.ini` 的 23 个路径选项和设置里的 MAME 目录增加「浏览」按钮，弹出目录选择器（服务端 `/api/fs` 列目录，可切盘符、上一级、粘贴路径回车跳转；多路径选项 `;` 追加）。弹窗固定尺寸（680×540），不随内容跳动。
- **设置 / MAME 选项界面重整**：设置行改为固定两列网格（右侧控件列 400px，所有控件左右边缘对齐，路径控件不再双边框）；MAME 选项页顶部吸顶区 = 分类标签在上、搜索栏在下，搜索只作用于当前分类；去掉重复的「保存到 mame.ini」按钮，底部唯一保存按钮统一叫「保存设置」；切换页签不再丢失未保存的 mame.ini 修改。
- **好玩度评价**：首页随机精选卡片提供「好玩度 👎 N 👍」大拇指调节器（-10 ~ 10，默认 0，可为负数，`POST /api/random/rate`，表 `rating`）；分数越高随机精选越容易抽到它，越低越难（权重 `2^(分数/2)`：每 +2 分翻倍，每 −2 分减半）。旧的「还可以/不好玩」票数启动时自动迁移（还可以→+2，不好玩→−2），旧 0–10 分制（默认 5）一次性平移为 0 为中性。
- **详情面板标签顺序**：「图集」提到第一位并作为默认标签（图集 / 概览 / 资料 / ROM / 详情）。
- **列表工具栏重排**：一排左对齐紧贴列表上方——最左是排序下拉框（新增「按好玩度」「按游玩次数」，方向按字段自动取自然序，不再有单独的升降序箭头）、结果数、筛选按钮、统计胶囊（累计游玩次数、平均好玩度 · 已评台数）。游玩次数在每次启动游戏时累计，列表行显示「已玩 N」「好玩度 N」标签；封面网格视图改为虚拟滚动（容器按全部行数撑开，滚动条长度正确、可拉到底）。
- **应用窗口化细节**：页面禁用浏览器右键菜单（输入框内保留复制/粘贴菜单）；列表首屏一次取 300 条并向下预取约两屏，后续分页请求带 `total` 跳过重复 `COUNT(*)`，滚动时不再先出现空白占位行。
- **启动游戏时游戏窗口置前**：启动 mame 后自动把游戏窗口带到最前（临时置顶再取消置顶 + 激活），浏览器应用窗口不会压在游戏上。
- **首次建库并行化**：ROM zip 索引与逐机台审计改为多线程并发（`thread::scope` + 原子计数），DAT 资料（mameinfo/command/gameinit/story/sysinfo/history/scores/cn）并行解析，机台行数据（detail JSON / 拼音 / 控制集合）并行准备；机台批量写入先删索引再一次性重建。
- **启动不再闪窗**：debug 与 release 统一为 Windows GUI 子系统（debug 版启动不再弹出控制台 / 终端窗口，输出仍可被父终端继承）；浏览器创建应用窗口时先隐藏、后显示，程序在窗口还隐藏时（按 Chromium 窗口类 `Chrome_WidgetWin_1` 识别新窗口，12ms 轮询）就把它设到屏幕居中 1500×940 —— 窗口第一次可见就在最终位置，不再先在左上角闪一下再跳过去。
- **设置里的数字步进器**铺满整行（− 在最左、数字居中、+ 在最右），不再挤在左侧留一大片空白。
- **设置 → 关于**：新增「关于」页签——写明 MXUI·RS 基于 MXUI 重新构建、原作者 PeerLessSoul、项目地址链接；MAME 选项页底部保存按钮统一显示「保存设置」。
- **单实例**：重复启动 exe 时检测到同配置的实例已在运行，直接唤出已有窗口后退出，不再起第二个服务和第二个窗口。
- **仅本机来源校验**：HTTP 服务拒绝 Host 非回环地址或带外站 `Origin` 的请求（防 DNS rebinding / 网页跨站访问本地接口）。
- **代码清理**：编译 0 警告（删除未使用函数 / 常量 / 导入），清理导出接口死代码。

## v1.0.8 变更（相对 v1.0.7）

- **默认外壳改为系统浏览器应用窗口**：直接运行 exe（不带参数）默认用系统默认浏览器的应用窗口打开界面（Chromium `--app=URL`，用浏览器自己的档案），程序目录里**不再生成 `data\webview2`**。内嵌 WebView2 窗口改为可选：`--webview` 参数，或 设置 → 外观 → 界面外壳（配置项 `shell`: `app` / `webview` / `browser`，重启生效）。只有找不到任何默认浏览器时才回退到内嵌 WebView2。
- 去掉界面与文档里的「Arcade Vault」字样：窗口标题 / 页面标题改为 `MXUI·RS`，主题副标题移除。
- 修复：应用窗口居中只作用于新开的窗口（启动前先记录已有同标题窗口，避免误移其它实例的窗口）。

## v1.0.7 变更（相对 v1.0.6）

- **`--app` 应用窗口模式（不生成任何浏览器文件）**：用系统默认浏览器承载界面——Chromium 系（Edge / Chrome / Brave / Vivaldi …）以 `--app=URL` 打开无地址栏的应用窗口，使用浏览器自己的档案，程序目录里不再产生 `webview2\`；Firefox 等非 Chromium 默认浏览器自动退回普通标签页。
- **默认浏览器不写死路径**：Windows 读注册表 `HKCU\...\UrlAssociations\http\UserChoice` → `ProgId` → `HKCR\<ProgId>\shell\open\command`（兜底 `App Paths`）；Linux 用 `xdg-settings get default-web-browser` → `.desktop` 的 `Exec=`（兜底 `$BROWSER`、`PATH` 扫描）。可用 `MXUI_BROWSER=<exe>` 覆盖。
- **新增 `--print-browser`**：打印探测到的默认浏览器及是否 Chromium 后退出。
- **首次启动窗口居中**：没有已保存位置（首次运行，或保存的位置已不在屏幕上）时，窗口在主屏工作区居中；之后仍按记忆的几何位置恢复。`--app` 窗口同样居中并设为 1500×940 逻辑尺寸。

## v1.0.6 变更（相对 v1.0.5）

- **运行时文件全部收进便携 `data\`**：撤销 v1.0.5 的 LOCALAPPDATA 改动，WebView2 档案回到 `<exe>\data\webview2`。`<exe>\data\` 自包含：`config.json` + `mxui.db` + `webview2\`，删掉 data 目录即完全重置；不往 `%LOCALAPPDATA%` / `%APPDATA%` 写任何东西。

## v1.0.5 变更（相对 v1.0.4）

- （已由 v1.0.6 撤销）WebView2 档案改存 `%LOCALAPPDATA%\mxui-rs\webview2`。

## v1.0.4 变更（相对 v1.0.3）

- **窗体四角圆角（抗锯齿）**：DWM 逐像素透明只作用于四角 28px 见方区域（`DwmEnableBlurBehindWindow` + 区域并集，`src/main.rs` 的 `mod corners`），窗口其余部分仍走不透明合成路径；前端配合 `clip-path: inset(0 round 14px)` 得到平滑圆角。窗口最大化时自动关闭四角透明与圆角裁切（`WindowEvent::Resized` 与 `html.chrome.maxed`）。相比 v1.0.3 的整窗透明，不再让整窗进入玻璃合成路径（该路径被怀疑是列表滚动闪烁的来源）。
- **自定义表单控件（替换所有原生控件）**：
  - 下拉：原生 `<select>` 升级为玻璃质感按钮 + 悬浮菜单（portal 到 body，不被弹窗裁剪；支持 ↑/↓ 切换、Esc / 外部点击收起），覆盖主界面排序、设置的语言 / 视图 / 主题以及全部 MAME 枚举选项；原生 select 仍作为取值载体，原有 `.value` 读写与 change 监听照常工作；
  - 数字：原生 number 的白色三角步进器换成 `− 输入 +`（滚轮可调、按 min/max 夹取、带单位显示）；
  - 复选 / 开关：复选框改为渐变勾选样式，滑动开关保持原样；
  - 路径：等宽字体输入框 + 文件夹图标；多值（如 HLSL 的 RGB 三元组）拆成逗号分隔的多个小输入框。
- **MAME 选项页重做（318 项，按类型渲染 + 中文作用说明）**：
  - 新增 `web/ini_meta.js`：覆盖 mame.ini 全部 318 个键（与 `mame.exe -showusage` 核对），每项给出类型（开关 80 / 数字 87 / 路径 23 / 文本 76 / 选择 33 / 多值 19）与中文说明；
  - 每项显示「键名 + 类型徽标 + 中文说明 + 对应控件」；
  - 选项页内再分子标签：常用 38 / 显示 178 / 音频 11 / 输入 33 / 路径 37 / 系统 59 / 全部 318；搜索框同时匹配键名与中文说明（搜索时跨全部选项）；
  - 修改项高亮（`.dirty`），点「保存到 mame.ini」一次写回（原文件备份为 `mame.ini.mxui-rs.bak`）。
- **启动不再卡主线程 + 等待模态窗**：
  - 数据库初始化、收藏导入从主线程移到后端线程（`spawn_blocking`），数据导入 / ROM 审计继续在后台任务里跑，主线程只负责起窗口；
  - 前端启动即显示等待模态窗（阶段名、进度条、百分比、机台数），完成后自动关闭并刷新列表；未找到 MAME 时在窗内直接给出「打开设置 / 重试」。
- **列表滚动闪烁修复（增量渲染）**：列表 / 网格改为键控增量更新——只增删进出视口的行、骨架行在有数据时原地替换、网格按块签名重建，不再每次滚动 `innerHTML` 重建整屏。
- **代码解耦与设置页修复**：前端拆为 `ui_kit.js`（自定义控件 + 启动等待窗）、`ini_tab.js`（MAME 选项页）、`app.js`（壳层）；Rust 四角逻辑独立为 `src/corners.rs`。设置页改用草稿对象——在各标签间切换不再丢失未保存的修改，直接关闭弹窗会还原主题预览；MAME 选项页加了过期渲染守卫（快速切换标签时不会用旧结果覆盖新页面）。

## v1.0.3 变更（相对 v1.0.2）

- **四边都不再显示系统边框色**：Windows 10 会给带 DWM 窗框的窗口（tao 默认的「无边框 + 阴影」模式）在左/右/下画 1px 强调色边框（聚焦时绿色、失焦灰色），顶部因为没有窗框反而不画；v1.0.2 试图给顶部补 1px 非客户区，结果 Windows 直接画出了一整条强调色系统标题栏 + 系统按钮（两个标题栏）。现改为纯无边框窗口（`with_undecorated_shadow(false)`，不再保留 DWM 窗框）：
  - 四条边都没有边框色，窗口内容直接到边；
  - 四边/四角拖动缩放仍然可用（tao 自带命中测试，实测 left=HTLEFT(10) / right=HTRIGHT(11) / top=HTTOP(12) / bottom=HTBOTTOM(15) / 左上角=HTTOPLEFT(13)）；
  - 代价：Windows 的窗口投影（阴影）随之消失——Win10 上边框和阴影是同一套窗框，无法只留阴影不留边框（`DWMWA_BORDER_COLOR` 仅 Win11 支持，Win10 19045 返回 0x80070057）。
- **设置弹窗固定高度**：`min(660px, calc(100vh - 80px))`，切换标签页或在「MAME 选项」里筛选配置项时，弹窗不再跟着内容跳动（内容在弹窗内滚动）。

## v1.0.2 变更（相对 v1.0.1）

- 发布目录清理：`dist\` 只保留 `mxui-rs.exe`、`README.md`、`RELEASE_NOTES.md`、`docs\`；`data\`（`config.json`、`mxui.db`、WebView2 缓存 `data\webview2\`）是 exe 运行时在同级自己生成的，不随包发布。

## v1.0.1 修复（相对 v1.0.0）

- **启动不再弹控制台窗口**：release 构建改为 Windows GUI 子系统（`#![windows_subsystem = "windows"]`）；需要看日志时用 `mxui-rs.exe --console` 附加到当前终端。
- **设置对话框空白**：`设置` 按钮把点击事件对象当成了标签名，导致四个标签页都不渲染 → 已修复（常规 / 路径 / MAME 选项 / 外观）。
- **导出下载没有反应**：接入 WebView2 下载回调，导出的 `.lst` / `.dat` 直接写入用户「下载」文件夹（重名自动加 `-1`、`-2`），完成后界面 toast 提示保存路径。
- **双击标题栏最大化**：无边框窗体的首次按下会进入系统拖动循环、吞掉 dblclick → 改用按下事件 `detail>=2` 判定双击，切换最大化 / 还原。
- **点击列表项时中间列表闪烁**：选中/取消选中只就地切换 `.sel` 样式（`syncSelection()`），不再重建整个可见列表 DOM；数据块或可视范围变化时才重绘（渲染 key 去抖）。
- **图标 PNG 去掉 sRGB/gAMA 块**：消除 WebView2 加载图标时的 `libpng warning: ... chunk does not match sRGB` 提示。
- **窗口顶部多留 1px 间距**（自定义标题栏模式）。

## 本版功能

**界面**
- 2027 风格深色界面：左侧分类栏（18 个分组 + 计数）、Hero 卡片、虚拟滚动列表 / 封面网格、右侧详情面板（概览 / 资料 / ROM / 图集 / 详情）、设置对话框、mame.ini 编辑器、IPS / 导出弹窗、图集灯箱。
- 无边框自定义标题栏：拖动 / 双击最大化 / 最小化 / 关闭（wry IPC → tao）。
- 程序图标：exe 资源（多尺寸 ico）+ 窗口图标 + 前端 favicon / 品牌标（256px 内嵌，约 100 KB）。

**数据（SQLite，单文件 `data\mxui.db`）**
- 全量 `mame -listxml` 导入：50,368 台机台（可运行 12,738 / 缺 ROM 37,630）；DAT：mameinfo 25,063 / command 856 / gameinit 1,332 / history 39,053 / scores 12,264；收藏夹、自定义中文名；二次启动免重扫。
- 搜索：名称 / 英文名 / 中文名 / 厂商，以及中文拼音首字母（`三国战纪` → `sgzj`，`合金弹头` → `hjdt`）。
- 文件夹树：全部 / 收藏 / 可运行 / 缺 ROM / 机台类型 / 模拟状态 / 特性 / 原版·克隆 / 厂商 / 驱动来源 / 年份 / 玩家数 / 显示 / 分辨率 / 刷新率 / 声道 / 控制器 / CPU。

**功能**
- 启动 MAME：自动拼接 rompath（IPS 输出前置）、隐藏控制台，支持 `-state/-autosave/-record/-playback/-input_directory/-snapshot_directory/-nvram_directory/-mngwrite/-aviwrite/-wavwrite`、软件项、附加参数。
- ROM 审计（zip 中央目录 + CRC，merge/clone/romof/CHD/samples）、IPS 补丁应用、列表导出、mame.ini 分区编辑与保存（保留注释）。

**性能**
- SQLite `mmap_size=512MB` + 大页缓存；文件夹计数单遍聚合 + 后台预热；图集 zip 索引后台预热；前端启动并行请求。
- 实测：端口监听 ~0.26s；`/api/folders` 4.53s → 0.007s；图集冷 2.65s → 0.02s（预热后）；随机机台 0.24s → 0.02s；拼音搜索 0.84s → 0.09s；窗口出现 ~0.2s。

**便携与记忆**
- 配置与数据库固定在 `<exe 所在目录>\data\`（`config.json`、`mxui.db`），WebView2 用户数据缓存也放在 `data\webview2\`（不再在 exe 旁生成 `<exe>.WebView2`）；首次启动若发现旧 `%APPDATA%\mxui-rs\` 数据会自动复制过来。
- 发布包不含 `data\`：那是运行 exe 时自动生成的（含 300+ MB 的索引库与 WebView2 缓存），首次运行会自己建。
- 关闭时记住窗口位置 / 大小 / 最大化状态，下次启动恢复（位置不在主显示器内则回退默认）。
- 写入位置：仅 `<exe>\data\`；以及手动触发时写 `<mame_dir>\mame.ini`（+ `.bak`）与 `<mame_dir>\ipscache\`；导出文件写入 `%USERPROFILE%\Downloads\`。

## 运行要求

- Windows 10/11 x64，系统自带 Microsoft Edge WebView2 Runtime（缺失时自动回退默认浏览器模式）。
- MAME 0.289（或任意较新版本）；首次运行自动探测 MAME 目录（`--mame "G:\Game\Emue\Mame"` 可指定）。

## 快速开始

```powershell
# 解压后直接运行（默认内嵌 WebView 窗口）
mxui-rs.exe

# 指定 MAME 目录 / 端口 / 浏览器模式 / 强制重建索引
mxui-rs.exe --mame "G:\Game\Emue\Mame" --port 17890
mxui-rs.exe --browser
mxui-rs.exe --rebuild
mxui-rs.exe --console            # 从终端运行时把日志打印到当前控制台
```

- 首次启动会扫描 `mame -listxml` 与 ROM 目录，约 1–2 分钟；之后启动秒开。
- 想把现有索引一起带走：把旧的 `data\` 目录（`config.json` + `mxui.db`）放到 exe 旁边即可。

## 已知限制

- M1 播放器（依赖外部 `m1.exe`）未集成。
- softwarelist 软件条目浏览未实现（高级启动可手填软件名）。
- 视频预览未做 Range 请求。
- 7z ROM 审计未支持（当前只索引 `*.zip`）。

## 文件

- `mxui-rs.exe` — 单文件可执行（SHA-256 见 `temp\mxui\release_mxui-rs-v1.0.8.txt`）
- `README.md` — 完整说明（架构、API、写入位置审计、与 MxUI 对应关系）

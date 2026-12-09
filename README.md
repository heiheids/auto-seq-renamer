# 防重名自添序号器 (auto-seq-renamer)

> Windows 上监视一个文件夹，文件写入完成后自动追加 ** `_日期_6位序号` ** 后缀，并逐条记录到「序号记录.txt」。
> 纯 Win32 API + Rust 标准库，**零第三方依赖**，单文件绿色程序（约 226 KB），下载双击即用。

[![license](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-blue.svg)](#系统要求)
[![release](https://img.shields.io/github/v/release/heiheids/auto-seq-renamer?label=release)](https://github.com/heiheids/auto-seq-renamer/releases/latest)

![界面预览](docs/icon.png)

## 它解决什么问题

反复往同一个文件夹里保存同名文件时（`Trumpet.mp3`、`报告.docx`、`data.csv`……），普通做法是**覆盖**或**重名写入失败**。
本程序在文件落盘的瞬间给它加上唯一后缀：

```
报告.docx   →  报告_20261209_000001.docx
data.csv    →  data_20261209_000002.csv
Trumpet.mp3 →  Trumpet_20261209_000003.mp3
无扩展名     →  readme_20261209_000004
```

同时，「序号记录.txt」逐条留下**原文件名 / 文件大小 / 写入时间 / 赋予序号**，可随时追溯。

## 特性

- **不改扩展名、不限类型**——任何文件都按同一规则处理
- **只处理写完的文件**——正在下载/复制/写入的文件保持原名，写完约 0.2 秒后自动改名
- **毫秒级响应**——已写完的文件经快路径约 18~40 ms 完成改名
- **序号严格接续**——始终接续记录文件最后一条递增；无记录文件则新建，从 `000001` 开始
- **支持改名落盘**——下载工具以 `.part` → 正式名的重命名落盘同样会被捕获处理
- **初始补扫**——点击开始监控时对目录内尚未改名的存量文件批量补改名（后台线程、错峰确认、不卡界面）
- **零依赖、免安装**——单个 exe，不写注册表、不装运行库，约 226 KB
- **自带图标与主题**——exe 与窗口图标、扁平清新配色、DWM 同色标题栏

## 快速开始

1. 到 [Releases](https://github.com/heiheids/auto-seq-renamer/releases/latest) 下载 `auto-seq-renamer.exe`（即「防重名自添序号器」主程序，附件用 ASCII 名以兼容下载链接，下载后可自行改名）
2. 把它放进**需要监控的文件夹**
3. 双击运行 → 点击窗口顶部 **「开始监控」**（按钮显示「正在监控」即生效）
4. 往该文件夹写入文件，即可看到自动改名与记录

> 程序监控的是 **exe 所在目录的本层文件**，不含子目录。启动后默认为停止状态，需手动点「开始监控」。

## 界面

| 按钮 | 作用 |
|---|---|
| 开始监控 | 启动监控 + 初始补扫；运行中按钮显示「正在监控」 |
| 关闭监控 | 暂停监控，按钮恢复为「开始监控」 |
| 标题栏按钮 | 最小化 / 关闭（窗口标题栏右上角） |

下方文本区实时显示最近处理记录。

## 不处理的文件

- `序号记录.txt`（记录文件本身）
- 已带本程序后缀的文件（`_日期_6位序号` 结尾）
- 临时/下载中间扩展名：`.tmp .temp .part .partial .crdownload .download .downloading .!qB .!ut .td .tdcfg .aria2`
- `~$` 开头的 Office 临时文件、`.` 开头的隐藏文件、`desktop.ini`
- 子目录

> 说明：是否"写完"由 **文件大小/写入时间稳定 + 无写入句柄** 判定，**不按文件属性**判断——很多下载工具创建时会打"临时"属性、写完才清除，按属性判断会漏文件。

## 记录文件

与 exe 同目录的 `序号记录.txt`（UTF-8 with BOM），每行一条：

```
原文件名: 报告.docx | 文件大小: 10240 字节 | 写入时间: 2026-12-09 17:05:17 | 赋予序号: 000001
```

## 从源码构建

需要 **Rust 工具链**（MSVC target）和 **Windows SDK 的 `rc.exe`**（用于编译图标资源），无其他依赖。

```powershell
git clone https://github.com/heiheids/auto-seq-renamer.git
cd auto-seq-renamer
pwsh -File build.ps1
```

产物：`防重名自添序号器.exe`（`build.ps1` 会自动生成图标、编译资源并做 LTO + strip）。

### 源码结构

| 文件 | 说明 |
|---|---|
| `main.rs` | 全部程序逻辑（Win32 FFI、目录监控、写完确认、改名、界面绘制） |
| `tools/gen_icon.rs` | 生成 `icon.ico`（32/16 双尺寸，手绘 PNG 编码） |
| `app.rc` | 图标资源与 manifest 引用 |
| `app.manifest` | Common-Controls v6 + DPI 感知 |
| `build.ps1` | 一键构建脚本 |

### 实现要点

- `ReadDirectoryChangesW` 重叠 I/O，单挂起操作 + `GetOverlappedResult` 取字节数
- 同时处理 `FILE_ACTION_ADDED` 与 `FILE_ACTION_RENAMED_NEW_NAME`（下载工具以重命名落盘）
- 候选确认双路径：快路径 5 ms 采样（≤60 ms 判定）+ 慢路径 50 ms 复查
- 占用但仍稳定 5 秒 → 判定为只读常驻进程，强制改名
- 界面为 owner-draw 按钮 + owner-draw 文本区，`WM_DRAWITEM` 自绘，DWM 标题栏着色

## 系统要求

- Windows 10 2004 及以上 / Windows 11（标题栏着色依赖 DWM 属性；更早版本仍可使用，仅标题栏不变色）
- x64

## 已知边界

- **零间隔排他写入**：若写入器以"重名即失败"方式创建文件且两次写入间隔小于几十毫秒，改名释放名字的时间窗可能来不及，建议间隔 ≥ 50 ms
- 文件被"不含删除共享"的句柄占用时，Windows 内核禁止任何进程改名该文件，程序会持续重试，句柄关闭后立即补改名
- 仅监控单层目录，不递归子目录

## 许可证

[MIT](LICENSE) © 2026 heiheids

// 防重名自添序号器
// 功能：监控程序所在目录，新写入的文件自动追加 "_日期_6位序号" 后缀（保留原扩展名），
//       并在 序号记录.txt 中逐条记录：原文件名 | 文件大小 | 写入时间 | 赋予序号。
//       序号严格接续记录文件中最后一条记录；无记录文件则新建并从 000001 开始。
// 实现：纯 Win32 API（FFI 手工声明），零第三方依赖，单文件 exe。
#![windows_subsystem = "windows"]
#![allow(non_snake_case, dead_code)]

use std::ffi::{c_void, OsStr};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

type HANDLE = *mut c_void;
type HWND = *mut c_void;
const INVALID_HANDLE_VALUE: HANDLE = -1isize as *mut c_void;

// ---------------- 常量 ----------------
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF0000;
const WS_VISIBLE: u32 = 0x10000000;
const WS_CHILD: u32 = 0x40000000;
const WS_BORDER: u32 = 0x00800000;
const WS_VSCROLL: u32 = 0x00200000;
const ES_MULTILINE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_READONLY: u32 = 0x0800;
const CW_USEDEFAULT: i32 = 0x80000000u32 as i32;
const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_COMMAND: u32 = 0x0111;
const WM_APP_LOG: u32 = 0x8001;
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_SCROLLCARET: u32 = 0x00B7;
const GENERIC_READ: u32 = 0x80000000;
const FILE_SHARE_ALL: u32 = 0x00000007;
const FILE_SHARE_READ: u32 = 0x00000001;
const OPEN_EXISTING: u32 = 0x00000003;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x00000080;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x02000000;
const FILE_FLAG_OVERLAPPED: u32 = 0x40000000;
const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x00000001;
const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x00000010;
const FILE_ACTION_ADDED: u32 = 0x00000001;
// 同目录内"改名/移动进入"也报告为新出现文件：下载工具普遍以 .part→正式名
// 的重命名落盘，若只处理 ADDED 会永久漏掉这类文件
// 注意：RENAMED_OLD_NAME=4（旧名消失，不处理），RENAMED_NEW_NAME=5（新名出现，要处理）
const FILE_ACTION_RENAMED_NEW_NAME: u32 = 0x00000005;
const WAIT_OBJECT_0: u32 = 0x00000000;
const WAIT_TIMEOUT: u32 = 0x00000102;
const INVALID_FILE_ATTRIBUTES: u32 = 0xFFFFFFFF;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x00000010;
const ICON_ID: isize = 101; // 与 app.rc 中一致
const LOG_NAME: &str = "序号记录.txt";

// ---------------- 扁平清新配色（COLORREF = R|G<<8|B<<16）----------------
const CLR_BG: u32 = 0x00F3F5E8;         // RGB(232,245,243) 薄荷底
const CLR_PRIMARY: u32 = 0x0096A317;    // RGB(23,163,150) 主青绿
const CLR_PRIMARY_DARK: u32 = 0x00798410; // RGB(16,132,121) 按下/深青绿
const CLR_TEXT: u32 = 0x00464A15;       // RGB(21,74,70) 深青文字
const CLR_PANEL: u32 = 0x00FCFCF8;      // RGB(248,252,252) 文本区底
const CLR_BORDER: u32 = 0x00D3D8B2;     // RGB(178,216,211) 浅青描边
const CLR_BTN2: u32 = 0x00F8F9F4;       // RGB(244,249,248) 次按钮底
const CLR_WHITE: u32 = 0x00FFFFFF;
const CLR_CAPTION: u32 = 0x00EFF2DF;    // RGB(223,242,239) 标题栏同色系

// 绘制/消息常量
const WM_DRAWITEM: u32 = 0x002B;
const WM_CTLCOLORED: u32 = 0x004F;
const WM_PAINT: u32 = 0x000F;
const WM_SETFONT: u32 = 0x0030;
const ODS_SELECTED: u32 = 0x0001;
const BS_OWNERDRAW: u32 = 0x000B;
const SS_OWNERDRAW: u32 = 0x000D;
const DT_SINGLELINE: u32 = 0x0020;
const DT_VCENTER: u32 = 0x0004;
const DT_CENTER: u32 = 0x0001;
const DT_CALCRECT: u32 = 0x0400;
const TRANSPARENT: i32 = 1;
const DWMWA_CAPTION_COLOR: u32 = 35;
const DWMWA_TEXT_COLOR: u32 = 36;
const BTN_START: usize = 1;
const BTN_STOP: usize = 2;

// ---------------- Win32 结构 ----------------
#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wParam: usize,
    lParam: isize,
    time: u32,
    pt: POINT,
}

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: u32,
    style: u32,
    lpfnWndProc: unsafe extern "system" fn(HWND, u32, usize, isize) -> isize,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HANDLE,
    hIcon: HANDLE,
    hCursor: HANDLE,
    hbrBackground: HANDLE,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: HANDLE,
}

#[repr(C)]
struct OVERLAPPED {
    Internal: usize,
    InternalHigh: usize,
    Offset: u32,
    OffsetHigh: u32,
    hEvent: HANDLE,
}

#[repr(C)]
struct SYSTEMTIME {
    wYear: u16,
    wMonth: u16,
    wDayOfWeek: u16,
    wDay: u16,
    wHour: u16,
    wMinute: u16,
    wSeconds: u16,
    wMilliseconds: u16,
}

#[repr(C)]
struct FILE_NOTIFY_INFORMATION {
    NextEntryOffset: u32,
    Action: u32,
    FileNameLength: u32,
    FileName: [u16; 1],
}

#[repr(C)]
struct DRAWITEMSTRUCT {
    CtlType: u32,
    CtlID: u32,
    itemID: u32,
    itemAction: u32,
    itemState: u32,
    hwndItem: HWND,
    hdc: HANDLE,
    rcItem: RECT,
    itemData: usize,
}

#[repr(C)]
struct PAINTSTRUCT {
    hdc: HANDLE,
    erasing: i32,
    fErase: i32,
    rcPaint: RECT,
    fRestore: i32,
    fIncUpdate: i32,
    rgbReserved: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FILETIME_DW {
    lo: u32,
    hi: u32,
}

#[repr(C)]
struct WIN32_FIND_DATAW {
    dwFileAttributes: u32,
    ftCreationTime: FILETIME_DW,
    ftLastAccessTime: FILETIME_DW,
    ftLastWriteTime: FILETIME_DW,
    nFileSizeHigh: u32,
    nFileSizeLow: u32,
    dwReserved0: u32,
    dwReserved1: u32,
    cFileName: [u16; 260],
    cAlternateFileName: [u16; 14],
}

// ---------------- Win32 外部函数 ----------------
#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        dwExStyle: u32,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: u32,
        x: i32,
        y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: HANDLE,
        hInstance: HANDLE,
        lpParam: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, wParam: usize, lParam: isize) -> isize;
    fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: u32, wMsgFilterMax: u32) -> i32;
    fn TranslateMessage(lpMsg: *const MSG) -> i32;
    fn DispatchMessageW(lpMsg: *const MSG) -> isize;
    fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> i32;
    fn DestroyWindow(hWnd: HWND) -> i32;
    fn PostQuitMessage(nExitCode: i32);
    fn PostMessageW(hWnd: HWND, msg: u32, wParam: usize, lParam: isize) -> i32;
    fn SendMessageW(hWnd: HWND, msg: u32, wParam: usize, lParam: isize) -> isize;
    fn LoadIconW(hInstance: HANDLE, lpIconName: *const u16) -> HANDLE;
    fn LoadCursorW(hInstance: HANDLE, lpCursorName: *const u16) -> HANDLE;
    fn GetSysColorBrush(i: i32) -> HANDLE;
    fn MoveWindow(hWnd: HWND, x: i32, y: i32, nWidth: i32, nHeight: i32, bRepaint: i32) -> i32;
    fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> i32;
    fn BeginPaint(hWnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HANDLE;
    fn EndPaint(hWnd: HWND, lpPaint: *const PAINTSTRUCT) -> i32;
    fn InvalidateRect(hWnd: HWND, lpRect: *const RECT, bErase: i32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> HANDLE;
    fn CreatePen(style: i32, width: i32, color: u32) -> HANDLE;
    fn SelectObject(hdc: HANDLE, obj: HANDLE) -> HANDLE;
    fn DeleteObject(obj: HANDLE) -> i32;
    fn RoundRect(hdc: HANDLE, left: i32, top: i32, right: i32, bottom: i32, e: i32, er: i32) -> i32;
    fn Rectangle(hdc: HANDLE, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn FillRect(hdc: HANDLE, lprect: *const RECT, hbr: HANDLE) -> i32;
    fn SetTextColor(hdc: HANDLE, color: u32) -> u32;
    fn SetBkMode(hdc: HANDLE, mode: i32) -> i32;
    fn DrawTextW(
        hdc: HANDLE,
        lpchText: *const u16,
        cchText: i32,
        lprect: *mut RECT,
        format: u32,
    ) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeOut: u32,
        charset: u32,
        outputPrecision: u32,
        clipPrecision: u32,
        quality: u32,
        pitchAndFamily: u32,
        faceName: *const u16,
    ) -> HANDLE;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: HWND,
        dwAttribute: u32,
        pvAttribute: *const c_void,
        cbAttribute: u32,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lpModuleName: *const u16) -> HANDLE;
    fn CreateFileW(
        lpFileName: *const u16,
        dwDesiredAccess: u32,
        dwShareMode: u32,
        lpSecurityAttributes: *mut c_void,
        dwCreationDisposition: u32,
        dwFlagsAndAttributes: u32,
        hTemplateFile: HANDLE,
    ) -> HANDLE;
    fn ReadDirectoryChangesW(
        hDirectory: HANDLE,
        lpBuffer: *mut c_void,
        nBufferLength: u32,
        bWatchSubtree: i32,
        dwNotifyFilter: u32,
        lpBytesReturned: *mut u32,
        lpOverlapped: *mut OVERLAPPED,
        lpCompletionRoutine: *mut c_void,
    ) -> i32;
    fn WaitForSingleObject(hHandle: HANDLE, dwMilliseconds: u32) -> u32;
    fn CloseHandle(hObject: HANDLE) -> i32;
    fn CancelIoEx(hFile: HANDLE, lpOverlapped: *mut OVERLAPPED) -> i32;
    fn CreateEventW(
        lpEventAttributes: *mut c_void,
        bManualReset: i32,
        bInitialState: i32,
        lpName: *const u16,
    ) -> HANDLE;
    fn GetFileSizeEx(hFile: HANDLE, lpFileSize: *mut i64) -> i32;
    fn GetOverlappedResult(
        hFile: HANDLE,
        lpOverlapped: *mut OVERLAPPED,
        lpNumberOfBytesTransferred: *mut u32,
        bWait: i32,
    ) -> i32;
    fn GetFileTime(
        hFile: HANDLE,
        lpCreationTime: *mut u64,
        lpLastAccessTime: *mut u64,
        lpLastWriteTime: *mut u64,
    ) -> i32;
    fn FileTimeToLocalFileTime(lpFileTime: *const u64, lpLocalFileTime: *mut u64) -> i32;
    fn FileTimeToSystemTime(lpFileTime: *const u64, lpSystemTime: *mut SYSTEMTIME) -> i32;
    fn GetLocalTime(lpSystemTime: *mut SYSTEMTIME);
    fn MoveFileExW(lpExistingFileName: *const u16, lpNewFileName: *const u16, dwFlags: u32) -> i32;
    fn GetFileAttributesW(lpFileName: *const u16) -> u32;
    fn FindFirstFileW(lpFileNamePath: *const u16, lpFindFileData: *mut WIN32_FIND_DATAW) -> HANDLE;
    fn FindNextFileW(hFindFile: HANDLE, lpFindFileData: *mut WIN32_FIND_DATAW) -> i32;
    fn FindClose(hFindFile: HANDLE) -> i32;
    fn GetLastError() -> u32;
    fn Sleep(dwMilliseconds: u32);
}

// ---------------- 全局状态 ----------------
static WATCHING: AtomicBool = AtomicBool::new(false);
static DIR_HANDLE: AtomicUsize = AtomicUsize::new(0);
static EDIT_HWND: AtomicUsize = AtomicUsize::new(0);
static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);
static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FONT_BTN: AtomicUsize = AtomicUsize::new(0);
static FONT_EDIT: AtomicUsize = AtomicUsize::new(0);
static EDIT_BRUSH: AtomicUsize = AtomicUsize::new(0);
static EDIT_RECT: Mutex<RECT> = Mutex::new(RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
});

// ---------------- 小工具 ----------------
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_path(p: &Path) -> Vec<u16> {
    wide_os(p.as_os_str())
}

fn utf16_to_string(v: &[u16]) -> String {
    String::from_utf16_lossy(v)
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn log_path(dir: &Path) -> PathBuf {
    dir.join(LOG_NAME)
}

fn push_pending(line: String) {
    if let Ok(mut g) = PENDING.lock() {
        g.push(line);
    }
}

// 诊断日志：写系统临时目录（绝不能写被监控目录），用于定位现场问题
fn fcm_dbg(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::temp_dir().join("fcm_debug.log"))
    {
        let _ = writeln!(f, "{}", msg);
    }
}

// 判断文件名是否已带本程序后缀：_YYYYMMDD_NNNNNN[.ext]
fn has_seq_suffix(name: &str) -> bool {
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    };
    let b = stem.as_bytes();
    if b.len() < 16 {
        return false;
    }
    let len = b.len();
    let digit = |c: u8| c.is_ascii_digit();
    b[len - 16] == b'_'
        && b[len - 7] == b'_'
        && b[len - 15..len - 7].iter().all(|&c| digit(c))
        && b[len - 6..len].iter().all(|&c| digit(c))
}

fn should_skip(name: &str) -> bool {
    if name.is_empty() {
        return true;
    }
    if name == LOG_NAME {
        return true; // 记录文件本身
    }
    if name.starts_with('~') || name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini")
    {
        return true; // 临时文件/隐藏类文件/系统配置
    }
    if name.contains('\\') || name.contains('/') || name.contains(':') {
        return true;
    }
    has_seq_suffix(name) // 已加过后缀的不再处理
}

fn read_log_lines(dir: &Path) -> Vec<String> {
    match fs::read(log_path(dir)) {
        Ok(mut v) => {
            if v.starts_with(&[0xEF, 0xBB, 0xBF]) {
                v = v[3..].to_vec();
            }
            String::from_utf8_lossy(&v)
                .lines()
                .map(|l| l.trim_end_matches('\r').to_string())
                .filter(|l| !l.trim().is_empty())
                .collect()
        }
        Err(_) => Vec::new(),
    }
}

// 严格按记录文件最后一条记录续号
fn next_seq(dir: &Path) -> u32 {
    const TAG: &str = "赋予序号: ";
    for line in read_log_lines(dir).iter().rev() {
        if let Some(pos) = line.find(TAG) {
            let rest = &line[pos + TAG.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u32>() {
                return if n >= 999999 { 1 } else { n + 1 };
            }
        }
    }
    1
}

fn write_log(dir: &Path, line: &str) {
    let p = log_path(dir);
    let mut data = fs::read(&p).unwrap_or_default();
    if !data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let mut v = vec![0xEF, 0xBB, 0xBF];
        v.extend_from_slice(&data);
        data = v;
    }
    data.extend_from_slice(line.as_bytes());
    data.extend_from_slice(b"\r\n");
    let _ = fs::write(&p, data);
}

unsafe fn file_time_str(ft: u64) -> String {
    if ft == 0 {
        return "未知".to_string();
    }
    let mut lt: u64 = 0;
    let mut st: SYSTEMTIME = std::mem::zeroed();
    if FileTimeToLocalFileTime(&ft, &mut lt) != 0 && FileTimeToSystemTime(&lt, &mut st) != 0 {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSeconds
        )
    } else {
        "未知".to_string()
    }
}

unsafe fn today_str() -> String {
    let mut st: SYSTEMTIME = std::mem::zeroed();
    GetLocalTime(&mut st);
    format!("{:04}{:02}{:02}", st.wYear, st.wMonth, st.wDay)
}

// ---------------- 核心：确认文件完全写入后才改名 ----------------
// 稳定窗口：大小与最后写入时间连续保持不变该时长，且探测无进程持有写入句柄
const STABLE_MS: u64 = 150;
const TICK_MS: u32 = 50;
// 句柄被占用但大小/写入时间连续 5 秒不变：判定为只读常驻进程而非写入者，强制改名
const FORCE_STABLE_MS: u64 = 5000;
const MAX_AGE_MS: u64 = 10 * 60 * 1000; // 超过 10 分钟仍未写完则放弃并提示

// 临时/下载中间文件：完全不处理（浏览器/下载工具的半成品）
fn is_temp_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let ext = match lower.rfind('.') {
        Some(i) if i > 0 => &lower[i + 1..],
        _ => "",
    };
    matches!(
        ext,
        "tmp" | "temp" | "part" | "partial" | "crdownload" | "download" | "downloading"
            | "!qb" | "!ut" | "td" | "tdcfg" | "aria2"
    )
}

// 已消失或是目录的文件不处理；返回 0=可处理 1=已消失 2=目录
// 注意：不再按 FILE_ATTRIBUTE_TEMPORARY 豁免——不少下载/保存工具在创建时
// 打临时属性、写完才清除，按属性豁免会漏掉正常文件；"是否写完"由
// 稳定窗口+写入句柄探测负责
unsafe fn skip_by_attr(full_w: &[u16]) -> u32 {
    let a = GetFileAttributesW(full_w.as_ptr());
    if a == INVALID_FILE_ATTRIBUTES {
        return 1;
    }
    if a & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return 2;
    }
    0
}

// 探测：以"不允许他人再写"的方式打开成功，说明当前没有进程正在写它
unsafe fn probe_idle(full_w: &[u16]) -> bool {
    let h = CreateFileW(
        full_w.as_ptr(),
        GENERIC_READ,
        FILE_SHARE_READ, // 不共享写：若有进程正持有写入句柄则会打开失败
        ptr::null_mut(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        false
    } else {
        CloseHandle(h);
        true
    }
}

unsafe fn size_mtime(full_w: &[u16]) -> Option<(i64, u64)> {
    let h = CreateFileW(
        full_w.as_ptr(),
        GENERIC_READ,
        FILE_SHARE_ALL,
        ptr::null_mut(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        // 打不开句柄（被独占占用）时退回目录元数据：FindFirst 不打开文件本身，
        // 仍能拿到大小/写入时间，用于判断文件是否仍在被写入
        let mut fd: WIN32_FIND_DATAW = std::mem::zeroed();
        let fh = FindFirstFileW(full_w.as_ptr(), &mut fd);
        if fh == INVALID_HANDLE_VALUE || fh.is_null() {
            return None;
        }
        FindClose(fh);
        let sz = ((fd.nFileSizeHigh as i64) << 32) | fd.nFileSizeLow as i64;
        let mt = fd.ftLastWriteTime.lo as u64 | ((fd.ftLastWriteTime.hi as u64) << 32);
        return Some((sz, mt));
    }
    let mut sz: i64 = 0;
    let ok = GetFileSizeEx(h, &mut sz) != 0;
    let mut mt: u64 = 0;
    GetFileTime(h, ptr::null_mut(), ptr::null_mut(), &mut mt);
    CloseHandle(h);
    if ok {
        Some((sz, mt))
    } else {
        None
    }
}

// 候选文件：出现后不立即改名，先观察其是否"写完"
struct Candidate {
    full: PathBuf,
    name: String,
    first_seen: std::time::Instant,
    last_size: i64,
    last_mtime: u64,
    stable_since: std::time::Instant,
    next_check: std::time::Instant,
    probe_fail_streak: u32,
}

// 快路径：5ms 连续采样，一旦"大小+写入时间连续一致且无写入句柄"立即改名
// （典型 10~40ms）；最多观察 60ms，未settled 返回 false 转入候选观察
unsafe fn try_fast_finish(c: &mut Candidate, dir: &Path, hwnd_usize: usize) -> bool {
    let fw2 = wide_path(&c.full);
    let mut prev: Option<(i64, u64)> = None;
    let mut settled: Option<(i64, u64)> = None;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(60);
    while std::time::Instant::now() < deadline {
        if let Some(cur) = size_mtime(&fw2) {
            if let Some(p) = prev {
                if p == cur && probe_idle(&fw2) {
                    settled = Some(cur);
                    break;
                }
            }
            prev = Some(cur);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if let Some((s, m)) = settled {
        c.last_size = s;
        c.last_mtime = m;
        if let Some(line) = try_finish_candidate(dir, c) {
            fcm_dbg(&format!("fast rename {}", c.name));
            push_pending(line);
            notify_ui(hwnd_usize);
            return true;
        }
        fcm_dbg(&format!("fast rename FAILED {}", c.name));
        return false;
    }
    fcm_dbg("fast not settled -> defer");
    false
}

unsafe fn notify_ui(hwnd_usize: usize) {
    let w = hwnd_usize as HWND;
    if !w.is_null() {
        PostMessageW(w, WM_APP_LOG, 0, 0);
    }
}

// 刷新"开始监控"按钮区域（按钮文字随监控状态切换）
unsafe fn invalidate_start_btn() {
    let hwnd = MAIN_HWND.load(Ordering::Relaxed) as HWND;
    if hwnd.is_null() {
        return;
    }
    let r = RECT {
        left: 10,
        top: 10,
        right: 134,
        bottom: 50,
    };
    InvalidateRect(hwnd, &r, 1);
}

// 对已确认写完的候选执行改名 + 写记录
unsafe fn try_finish_candidate(dir: &Path, c: &Candidate) -> Option<String> {
    let fw = wide_path(&c.full);
    // 取写入时间（改名前）；打不开句柄时退回目录元数据
    let mut h = CreateFileW(
        fw.as_ptr(),
        GENERIC_READ,
        FILE_SHARE_ALL,
        ptr::null_mut(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    let mut tries = 0;
    while (h == INVALID_HANDLE_VALUE || h.is_null()) && tries < 5 {
        Sleep(200);
        h = CreateFileW(
            fw.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_ALL,
            ptr::null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        );
        tries += 1;
    }
    let mut wt: u64 = 0;
    if h != INVALID_HANDLE_VALUE && !h.is_null() {
        GetFileTime(h, ptr::null_mut(), ptr::null_mut(), &mut wt);
        CloseHandle(h);
    } else {
        let mut fd: WIN32_FIND_DATAW = std::mem::zeroed();
        let fh = FindFirstFileW(fw.as_ptr(), &mut fd);
        if fh != INVALID_HANDLE_VALUE && !fh.is_null() {
            FindClose(fh);
            wt = fd.ftLastWriteTime.lo as u64 | ((fd.ftLastWriteTime.hi as u64) << 32);
        }
    }
    let time_str = file_time_str(wt);

    // 拆分主名与扩展名（保留原扩展名）
    let name = &c.name;
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name.as_str(), ""),
    };
    let date = today_str();

    // 从记录文件取下一序号并改名
    let mut seq = next_seq(dir);
    let mut ok = false;
    for _ in 0..12 {
        let seq_str = format!("{:06}", seq);
        let new_name = format!("{}_{}_{}{}", stem, date, seq_str, ext);
        let new_w = wide_path(&dir.join(&new_name));
        if GetFileAttributesW(new_w.as_ptr()) != INVALID_FILE_ATTRIBUTES {
            seq += 1; // 极端情况下目标已存在，顺延
            continue;
        }
        if MoveFileExW(fw.as_ptr(), new_w.as_ptr(), 0) != 0 {
            ok = true;
            break;
        }
        let e = GetLastError();
        if e == 32 || e == 5 {
            Sleep(400); // 文件被占用/无权限，稍后重试同一序号
        } else {
            seq += 1;
        }
    }
    if !ok {
        return None;
    }

    let line = format!(
        "原文件名: {} | 文件大小: {} 字节 | 写入时间: {} | 赋予序号: {:06}",
        name, c.last_size, time_str, seq
    );
    write_log(dir, &line);
    Some(line)
}

// 周期检查候选：大小+写入时间稳定且无写入者 → 改名；超时/消失 → 移除
unsafe fn check_candidates(cands: &mut Vec<Candidate>, dir: &Path, hwnd_usize: usize) {
    let now = std::time::Instant::now();
    let mut i = 0;
    while i < cands.len() {
        if !WATCHING.load(Ordering::SeqCst) {
            return;
        }
        // 错峰节流：每个候选每 50ms 最多检查一次，避免大量文件时 IO 集中
        if now < cands[i].next_check {
            i += 1;
            continue;
        }
        cands[i].next_check = now + std::time::Duration::from_millis(50);
        let fw = wide_path(&cands[i].full);
        if now.duration_since(cands[i].first_seen).as_millis() as u64 > MAX_AGE_MS {
            fcm_dbg(&format!("skip timeout {}", cands[i].name));
            push_pending(format!("跳过改名（长时间未写入完成）: {}", cands[i].name));
            notify_ui(hwnd_usize);
            cands.remove(i);
            continue;
        }
        // 文件属性不存在才视为消失；打开失败（如被独占写入）视为"仍在写入"
        if GetFileAttributesW(fw.as_ptr()) == INVALID_FILE_ATTRIBUTES {
            cands.remove(i);
            continue;
        }
        match size_mtime(&fw) {
            None => {
                // 被其他进程占用中：重置稳定计时，继续观察
                cands[i].stable_since = now;
                i += 1;
                continue;
            }
            Some((sz, mt)) => {
                if sz != cands[i].last_size || mt != cands[i].last_mtime {
                    cands[i].last_size = sz;
                    cands[i].last_mtime = mt;
                    cands[i].stable_since = now;
                    cands[i].probe_fail_streak = 0;
                    i += 1;
                    continue;
                }
                if now.duration_since(cands[i].stable_since).as_millis() as u64 >= STABLE_MS {
                    if probe_idle(&fw) {
                        let mut ok = false;
                        if let Some(line) = try_finish_candidate(dir, &cands[i]) {
                            fcm_dbg(&format!("tick rename {}", cands[i].name));
                            push_pending(line);
                            notify_ui(hwnd_usize);
                            ok = true;
                        }
                        if ok {
                            cands.remove(i);
                            continue;
                        }
                        cands[i].stable_since = now; // 改名失败：下轮重试
                    } else {
                        cands[i].probe_fail_streak += 1;
                        if cands[i].probe_fail_streak % 20 == 1 {
                            fcm_dbg(&format!(
                                "tick busy(文件被占用) {} streak={}",
                                cands[i].name, cands[i].probe_fail_streak
                            ));
                        }
                        // 长期稳定却仍被占用：视为只读常驻进程，强制改名
                        if now.duration_since(cands[i].stable_since).as_millis() as u64
                            >= FORCE_STABLE_MS
                        {
                            let mut ok = false;
                            if let Some(line) = try_finish_candidate(dir, &cands[i]) {
                                fcm_dbg(&format!(
                                    "tick force rename(稳定5秒但被占用) {}",
                                    cands[i].name
                                ));
                                push_pending(line);
                                notify_ui(hwnd_usize);
                                ok = true;
                            }
                            if ok {
                                cands.remove(i);
                                continue;
                            }
                            fcm_dbg(&format!(
                                "tick force rename FAILED(改名被占用进程阻挡) {}",
                                cands[i].name
                            ));
                            cands[i].stable_since = now;
                        }
                    }
                }
                i += 1;
            }
        }
    }
}

// 启动补扫：用最省资源的方式枚举目录（FindFirst/FindNext 单次系统调用，
// 属性/大小/修改时间一次带回，不逐文件打开），把"未改名"的存量文件
// 送入候选队列，由 tick 循环错峰分批确认改名，不阻塞界面。
unsafe fn scan_dir_initial(dir: &Path, candidates: &mut Vec<Candidate>) -> usize {
    let pattern = wide_path(&dir.join("*"));
    let mut fd: WIN32_FIND_DATAW = std::mem::zeroed();
    let h = FindFirstFileW(pattern.as_ptr(), &mut fd);
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return 0;
    }
    let now = std::time::Instant::now();
    let me = std::env::current_exe().ok();
    let mut added = 0usize;
    let mut idx = 0usize;
    let mut since_yield = 0usize;
    loop {
        // 文件名（到 NUL 为止）
        let mut len = 0usize;
        while len < 260 && fd.cFileName[len] != 0 {
            len += 1;
        }
        let name = utf16_to_string(&fd.cFileName[..len]);
        let is_dir = fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
        let full = dir.join(&name);
        if !name.is_empty()
            && name != "."
            && name != ".."
            && !is_dir
            && !should_skip(&name)
            && !is_temp_name(&name)
            && !candidates.iter().any(|c| c.name == name)
            && me.as_ref() != Some(&full) // 排除正在运行的自身 exe
        {
            let size = ((fd.nFileSizeHigh as i64) << 32) | fd.nFileSizeLow as i64;
            let mt =
                fd.ftLastWriteTime.lo as u64 | ((fd.ftLastWriteTime.hi as u64) << 32);
            // 错峰：每 40 个一批、批间 50ms，摊平 IO 尖峰
            let due = now + std::time::Duration::from_millis(300 + ((idx % 40) * 50) as u64);
            candidates.push(Candidate {
                full,
                name,
                first_seen: now,
                last_size: size,
                last_mtime: mt,
                stable_since: now,
                next_check: due,
                probe_fail_streak: 0,
            });
            added += 1;
            idx += 1;
        }
        since_yield += 1;
        if since_yield >= 256 {
            since_yield = 0;
            Sleep(0); // 主动让出时间片，保持系统流畅
        }
        if FindNextFileW(h, &mut fd) == 0 {
            break; // 枚举结束
        }
    }
    FindClose(h);
    added
}

// 挂载一次异步目录监控
unsafe fn arm_watch(h: HANDLE, buffer: &mut [u8; 65536], ov: &mut OVERLAPPED) -> bool {
    let mut returned: u32 = 0;
    ReadDirectoryChangesW(
        h,
        buffer.as_mut_ptr() as *mut c_void,
        buffer.len() as u32,
        0, // 只监控本层目录，不递归子目录
        FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
        &mut returned,
        ov,
        ptr::null_mut(),
    ) != 0
}

// ---------------- 监控线程 ----------------
fn watch_loop(hwnd_usize: usize, dir: PathBuf) {
    unsafe {
        let dir_w = wide_path(&dir);
        let h = CreateFileW(
            dir_w.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_ALL,
            ptr::null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
            ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            WATCHING.store(false, Ordering::SeqCst);
            fcm_dbg(&format!("watcher: 目录打开失败 err={}", GetLastError()));
            push_pending(format!("无法打开监控目录: {}", dir.display()));
            notify_ui(hwnd_usize);
            return;
        }
        DIR_HANDLE.store(h as usize, Ordering::SeqCst);
        fcm_dbg(&format!("watcher start dir={}", dir.display()));

        let mut buffer = [0u8; 65536];
        // 标准模式：同一时间只保持一个挂起的异步监控操作；
        // 停止时通过 CancelIoEx 取消挂起操作使等待返回。
        let event = CreateEventW(ptr::null_mut(), 0, 0, ptr::null());
        if event.is_null() {
            DIR_HANDLE.store(0, Ordering::SeqCst);
            CloseHandle(h);
            WATCHING.store(false, Ordering::SeqCst);
            return;
        }
        let mut ov = OVERLAPPED {
            Internal: 0,
            InternalHigh: 0,
            Offset: 0,
            OffsetHigh: 0,
            hEvent: event,
        };
        // 候选队列：已出现但尚未确认"完全写入"的文件
        let mut candidates: Vec<Candidate> = Vec::new();
        // 先挂载监控（补扫期间的事件也不漏），再对存量文件做初始补扫
        let mut armed = arm_watch(h, &mut buffer, &mut ov);
        fcm_dbg(&format!("arm_watch ok={}", armed));
        let added = scan_dir_initial(&dir, &mut candidates);
        fcm_dbg(&format!("scan added={}", added));
        if added > 0 {
            push_pending(format!(
                "初始扫描完成：{} 个存量文件待改名，将按批序处理",
                added
            ));
            notify_ui(hwnd_usize);
        }

        while WATCHING.load(Ordering::SeqCst) {
            if !armed {
                if !arm_watch(h, &mut buffer, &mut ov) {
                    let e = GetLastError();
                    fcm_dbg(&format!("arm_watch fail err={}", e));
                    if e == 995 || !WATCHING.load(Ordering::SeqCst) {
                        break; // 已取消或已停止
                    }
                    Sleep(200);
                    continue;
                }
                armed = true;
            }
            // 500ms 分片等待：有事件立即处理；空闲时周期复查候选文件
            let wr = WaitForSingleObject(event, TICK_MS);
            if !WATCHING.load(Ordering::SeqCst) {
                break;
            }
            if wr == WAIT_OBJECT_0 {
                let mut got: u32 = 0;
                // 注意：异步模式下 lpBytesReturned 恒为 0，实际字节数取自 GetOverlappedResult
                GetOverlappedResult(h, &mut ov, &mut got, 0);
                fcm_dbg(&format!("wake got={}", got));
                armed = false; // 本次操作已完成，下轮循环重新挂载
                if got > 0 {
                    let mut off = 0usize;
                    let total = got as usize;
                    while off + 12 <= total {
                        let ent = buffer.as_ptr().add(off) as *const FILE_NOTIFY_INFORMATION;
                        let action = (*ent).Action;
                        let name_len = (*ent).FileNameLength as usize;
                        let name = std::slice::from_raw_parts(
                            (&(*ent).FileName) as *const u16,
                            name_len / 2,
                        );
                        if action == FILE_ACTION_ADDED
                            || action == FILE_ACTION_RENAMED_NEW_NAME
                        {
                            let name_s = utf16_to_string(name);
                            fcm_dbg(&format!(
                                "{} {}",
                                if action == FILE_ACTION_ADDED {
                                    "ADDED"
                                } else {
                                    "RENAMED_NEW"
                                },
                                name_s
                            ));
                            if should_skip(&name_s) {
                                fcm_dbg("  skip: should_skip");
                            } else if is_temp_name(&name_s) {
                                fcm_dbg("  skip: temp name");
                            } else {
                                let full = dir.join(&name_s);
                                let fw = wide_path(&full);
                                let skip_reason = skip_by_attr(&fw);
                                if skip_reason != 0 {
                                    fcm_dbg(&format!(
                                        "  skip: attr({})",
                                        if skip_reason == 1 { "gone" } else { "dir" }
                                    ));
                                } else {
                                    let now = std::time::Instant::now();
                                    // 同名候选若仍在队列（旧实例已消失或重复事件）：
                                    // 就地更新候选重新确认，绝不能丢弃新事件，
                                    // 否则新文件永不改名、名字被占导致后续写入重名失败
                                    if let Some(pos) =
                                        candidates.iter().position(|c| c.name == name_s)
                                    {
                                        fcm_dbg("  update existing candidate");
                                        candidates[pos].first_seen = now;
                                        candidates[pos].last_size = -1;
                                        candidates[pos].last_mtime = 0;
                                        candidates[pos].stable_since = now;
                                        candidates[pos].next_check = now;
                                        candidates[pos].probe_fail_streak = 0;
                                        // 更新分支也走快路径，争取立即改名
                                        if try_fast_finish(&mut candidates[pos], &dir, hwnd_usize) {
                                            candidates.remove(pos);
                                        }
                                    } else {
                                        fcm_dbg("  new candidate");
                                        let mut cand = Candidate {
                                            full,
                                            name: name_s,
                                            first_seen: now,
                                            last_size: -1,
                                            last_mtime: 0,
                                            stable_since: now,
                                            next_check: now,
                                            probe_fail_streak: 0,
                                        };
                                        if !try_fast_finish(&mut cand, &dir, hwnd_usize) {
                                            candidates.push(cand);
                                        }
                                    }
                                }
                            }
                        }
                        let next = (*ent).NextEntryOffset as usize;
                        if next == 0 {
                            break;
                        }
                        off += next;
                    }
                }
            } else if wr != WAIT_TIMEOUT {
                break; // 异常或已取消
            }
            // 周期确认候选文件是否已完全写入
            check_candidates(&mut candidates, &dir, hwnd_usize);
        }
        DIR_HANDLE.store(0, Ordering::SeqCst);
        CloseHandle(event);
        CloseHandle(h);
        fcm_dbg("watcher exit");
    }
}

fn start_monitoring(hwnd: HWND) {
    if WATCHING.swap(true, Ordering::SeqCst) {
        return; // 已在运行
    }
    let dir = exe_dir();
    unsafe {
        append_ui_line(&format!("开始监控: {}", dir.display()));
    }
    let hid = hwnd as usize;
    let res = std::thread::Builder::new()
        .name("watcher".to_string())
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                watch_loop(hid, dir);
            }));
            if r.is_err() {
                fcm_dbg("watcher 线程 panic 退出");
                WATCHING.store(false, Ordering::SeqCst);
                push_pending(
                    "监控线程发生内部异常已自动停止，按钮已恢复为开始监控，请重新点击开始。".to_string(),
                );
                unsafe {
                    notify_ui(hid);
                }
            }
        });
    if res.is_err() {
        WATCHING.store(false, Ordering::SeqCst);
        unsafe {
            append_ui_line("监控线程启动失败！");
        }
    }
}

fn stop_monitoring() {
    if WATCHING.swap(false, Ordering::SeqCst) {
        unsafe {
            let h = DIR_HANDLE.load(Ordering::SeqCst);
            if h != 0 {
                CancelIoEx(h as HANDLE, ptr::null_mut());
            }
            append_ui_line("已关闭监控");
        }
    }
}

// ---------------- 界面 ----------------
unsafe fn append_to_edit(text: &str) {
    let edit = EDIT_HWND.load(Ordering::Relaxed) as HWND;
    if edit.is_null() || text.is_empty() {
        return;
    }
    let w = wide(text);
    SendMessageW(edit, EM_SETSEL, usize::MAX, -1isize); // 光标移到末尾
    SendMessageW(edit, EM_REPLACESEL, 0, w.as_ptr() as isize);
    SendMessageW(edit, EM_SCROLLCARET, 0, 0);
}

unsafe fn append_ui_line(line: &str) {
    let mut t = line.to_string();
    t.push_str("\r\n");
    append_to_edit(&t);
}

unsafe fn flush_pending() {
    let lines: Vec<String> = match PENDING.lock() {
        Ok(mut g) => g.drain(..).collect(),
        Err(_) => Vec::new(),
    };
    if lines.is_empty() {
        return;
    }
    let mut t = String::new();
    for l in &lines {
        t.push_str(l);
        t.push_str("\r\n");
    }
    append_to_edit(&t);
    invalidate_start_btn(); // 监控线程可能改变状态（如目录打开失败），同步刷新按钮字样
}

unsafe fn resize_children(hwnd: HWND) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    GetClientRect(hwnd, &mut r);
    let edit = EDIT_HWND.load(Ordering::Relaxed) as HWND;
    if !edit.is_null() {
        let w = (r.right - r.left - 16).max(60);
        let h = (r.bottom - r.top - 92).max(60);
        MoveWindow(edit, 8, 84, w, h, 1);
        if let Ok(mut er) = EDIT_RECT.lock() {
            *er = RECT {
                left: 8,
                top: 84,
                right: 8 + w,
                bottom: 84 + h,
            };
        }
        InvalidateRect(hwnd, ptr::null(), 1);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_COMMAND => {
            let id = wp & 0xFFFF;
            match id {
                BTN_START => {
                    start_monitoring(hwnd);
                    invalidate_start_btn();
                }
                BTN_STOP => {
                    stop_monitoring();
                    invalidate_start_btn();
                }
                _ => {}
            }
            0
        }
        WM_DRAWITEM => {
            let dis = &*(lp as *const DRAWITEMSTRUCT);
            draw_item(dis);
            0
        }
        WM_CTLCOLORED => {
            let hdc = lp as HANDLE;
            SetTextColor(hdc, CLR_TEXT);
            SetBkMode(hdc, TRANSPARENT);
            EDIT_BRUSH.load(Ordering::Relaxed) as isize
        }
        WM_PAINT => {
            // 文本区外圈 1px 浅青描边
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Ok(er) = EDIT_RECT.lock() {
                if er.right > er.left {
                    let pen = CreatePen(0, 1, CLR_BORDER);
                    let old = SelectObject(hdc, pen);
                    Rectangle(hdc, er.left - 1, er.top - 1, er.right + 1, er.bottom + 1);
                    SelectObject(hdc, old);
                    DeleteObject(pen);
                }
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_APP_LOG => {
            flush_pending();
            0
        }
        WM_SIZE => {
            resize_children(hwnd);
            0
        }
        WM_DESTROY => {
            stop_monitoring();
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// 自绘控件：扁平清新风格按钮与"监控目录"标签（不使用橙色点缀）
unsafe fn draw_item(dis: &DRAWITEMSTRUCT) {
    let hdc = dis.hdc;
    let id = dis.CtlID as usize;
    let pressed = dis.itemState & ODS_SELECTED != 0;
    let mut rc = dis.rcItem;
    match id {
        BTN_START => {
            let fill = if pressed { CLR_PRIMARY_DARK } else { CLR_PRIMARY };
            let brush = CreateSolidBrush(fill);
            FillRect(hdc, &mut rc, brush);
            DeleteObject(brush);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, CLR_WHITE);
            SelectObject(hdc, FONT_BTN.load(Ordering::Relaxed) as HANDLE);
            // 监控运行时按钮字样显示"正在监控"
            let label = if WATCHING.load(Ordering::Relaxed) {
                "正在监控"
            } else {
                "开始监控"
            };
            let t = wide(label);
            DrawTextW(
                hdc,
                t.as_ptr(),
                -1,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        BTN_STOP => {
            let fill = if pressed { CLR_BORDER } else { CLR_BTN2 };
            let brush = CreateSolidBrush(fill);
            FillRect(hdc, &mut rc, brush);
            DeleteObject(brush);
            let pen = CreatePen(0, 1, CLR_BORDER);
            let old = SelectObject(hdc, pen);
            let mut r2 = rc;
            r2.right -= 1;
            r2.bottom -= 1;
            Rectangle(hdc, r2.left, r2.top, r2.right, r2.bottom);
            SelectObject(hdc, old);
            DeleteObject(pen);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, CLR_PRIMARY_DARK);
            SelectObject(hdc, FONT_BTN.load(Ordering::Relaxed) as HANDLE);
            let t = wide("关闭监控");
            DrawTextW(
                hdc,
                t.as_ptr(),
                -1,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        5 => {
            // 监控目录标签：薄荷底 + 深青粗体文字（无橙色点缀）
            let brush = CreateSolidBrush(CLR_BG);
            FillRect(hdc, &mut rc, brush);
            DeleteObject(brush);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, CLR_TEXT);
            SelectObject(hdc, FONT_BTN.load(Ordering::Relaxed) as HANDLE);
            let dir = exe_dir();
            let t = wide(&format!("监控目录: {}", dir.display()));
            let mut tr = rc;
            tr.left += 6;
            DrawTextW(hdc, t.as_ptr(), -1, &mut tr, DT_VCENTER | DT_SINGLELINE);
        }
        _ => {}
    }
}

unsafe fn make_button(
    parent: HWND,
    hinst: HANDLE,
    text: &str,
    id: usize,
    x: i32,
    w: i32,
) -> HWND {
    let t = wide(text);
    let c = wide("BUTTON");
    CreateWindowExW(
        0,
        c.as_ptr(),
        t.as_ptr(),
        WS_CHILD | WS_VISIBLE | BS_OWNERDRAW,
        x,
        12,
        w,
        36,
        parent,
        id as HANDLE,
        hinst,
        ptr::null_mut(),
    )
}

fn main() {
    //  panic 捕获：线程 panic 不再静默，写入临时日志
    std::panic::set_hook(Box::new(|info| {
        fcm_dbg(&format!("PANIC: {}", info));
    }));
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());

        // 图标（来自 exe 内嵌资源 101）
        let mut icon = LoadIconW(hinst, ICON_ID as *const u16);
        if icon.is_null() {
            icon = LoadIconW(ptr::null_mut(), 32512isize as *const u16); // IDI_APPLICATION
        }
        let cursor = LoadCursorW(ptr::null_mut(), 32512isize as *const u16); // IDC_ARROW

        let class_name = wide("FcmXhClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: wnd_proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: icon,
            hCursor: cursor,
            hbrBackground: CreateSolidBrush(CLR_BG),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: icon,
        };
        if RegisterClassExW(&wc) == 0 {
            return;
        }

        let title = wide("防重名自添序号器");
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            660,
            500,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }

        // 标题栏使用同色系薄荷底 + 深青文字（Win10 2004+ / Win11 生效）
        let cap = CLR_CAPTION;
        DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &cap as *const u32 as *const c_void, 4);
        let ctxt = CLR_TEXT;
        DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, &ctxt as *const u32 as *const c_void, 4);

        // 字体与画刷
        let face = wide("Microsoft YaHei");
        FONT_BTN.store(
            CreateFontW(16, 0, 0, 0, 700, 0, 0, 0, 0, 0, 0, 0, 0, face.as_ptr()) as usize,
            Ordering::Relaxed,
        );
        FONT_EDIT.store(
            CreateFontW(16, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, face.as_ptr()) as usize,
            Ordering::Relaxed,
        );
        EDIT_BRUSH.store(CreateSolidBrush(CLR_PANEL) as usize, Ordering::Relaxed);

        // 顶部按钮：开始监控 / 关闭监控（最小化、关闭用标题栏右上角按钮）
        make_button(hwnd, hinst, "开始监控", BTN_START, 12, 120);
        make_button(hwnd, hinst, "关闭监控", BTN_STOP, 144, 120);

        // 监控目录提示（自绘）
        let scls = wide("STATIC");
        CreateWindowExW(
            0,
            scls.as_ptr(),
            ptr::null(),
            WS_CHILD | WS_VISIBLE | SS_OWNERDRAW,
            12,
            56,
            620,
            22,
            hwnd,
            5 as HANDLE,
            hinst,
            ptr::null_mut(),
        );

        // 记录文本窗口（无经典边框，外圈由父窗口自绘 1px 浅青描边）
        let ecls = wide("EDIT");
        let edit = CreateWindowExW(
            0,
            ecls.as_ptr(),
            ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY,
            8,
            84,
            636,
            390,
            hwnd,
            6 as HANDLE,
            hinst,
            ptr::null_mut(),
        );
        EDIT_HWND.store(edit as usize, Ordering::Relaxed);
        MAIN_HWND.store(hwnd as usize, Ordering::Relaxed);
        SendMessageW(edit, WM_SETFONT, FONT_EDIT.load(Ordering::Relaxed), 1);
        resize_children(hwnd);

        // 初始显示已有记录（最近 100 条）
        let dir = exe_dir();
        let mut init = String::from("程序已启动。默认停止监控，点击「开始监控」启动。\r\n");
        let old: Vec<String> = read_log_lines(&dir).into_iter().rev().take(100).collect();
        for l in old.iter().rev() {
            init.push_str(l);
            init.push_str("\r\n");
        }
        append_to_edit(&init);

        // 消息循环（默认停止监控状态，由用户点击按钮启动）
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let r = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
            if r <= 0 {
                break;
            }
            TranslateMessage(&mut msg);
            DispatchMessageW(&mut msg);
        }
    }
}

use super::*;
use std::{cell::RefCell, collections::HashMap, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

pub(super) fn reduced_motion() -> bool {
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) != 0
            && enabled == 0
    }
}

pub(super) struct Trigger {
    pub id: &'static str,
    pub key: String,
}
const TRAY: u32 = WM_APP + 0x431;
const BASE: i32 = 0x4e00;
const MENU: [(&str, &str); 10] = [
    ("show_window", "显示主窗口"),
    ("toggle_play", "播放 / 暂停"),
    ("previous", "上一首"),
    ("next", "下一首"),
    ("volume_up", "增大音量"),
    ("volume_down", "减小音量"),
    ("desktop_lyrics", "桌面歌词"),
    ("mini", "迷你播放器"),
    ("hide", "隐藏主窗口"),
    ("quit", "退出"),
];
enum Event {
    Startup,
    Close,
    Key(i32, usize),
    Show,
    Toggle,
    Menu,
    Recreate,
}
// The subclass runs on GPUI's window thread. Never borrow a Player from a
// synchronous Win32 callback (popup menus can start a nested message loop).
thread_local! {
    static EVENTS:RefCell<HashMap<HWND,(u32,async_channel::Sender<Event>)>>=RefCell::new(HashMap::new());
}
unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    if msg == WM_NCDESTROY {
        EVENTS.with(|m| {
            m.borrow_mut().remove(&hwnd);
        });
        unsafe {
            RemoveWindowSubclass(hwnd, Some(callback), TRAY as usize);
        }
    }
    let handled = EVENTS.with(|m| {
        let map = m.borrow();
        let Some((restart, tx)) = map.get(&hwnd) else {
            return false;
        };
        let event = match msg {
            WM_CLOSE => Event::Close,
            WM_HOTKEY if (BASE..BASE + 32).contains(&(w as i32)) => {
                Event::Key(w as i32, l as usize)
            }
            TRAY if w == 1 => match l as u32 {
                WM_LBUTTONUP => Event::Show,
                WM_MBUTTONUP => Event::Toggle,
                WM_RBUTTONUP => Event::Menu,
                _ => return true,
            },
            _ if msg != 0 && msg == *restart => Event::Recreate,
            _ => return false,
        };
        let _ = tx.try_send(event);
        msg != *restart
    });
    if handled {
        0
    } else {
        unsafe { DefSubclassProc(hwnd, msg, w, l) }
    }
}
fn chord(key: &str) -> Option<(u32, u32)> {
    let mut parts = key.split('+');
    let k = parts.next_back()?;
    let mut flags = 0;
    for part in parts {
        flags |= match part {
            "CTRL" => MOD_CONTROL,
            "SHIFT" => MOD_SHIFT,
            "ALT" => MOD_ALT,
            "LOGO" => MOD_WIN,
            _ => return None,
        };
    }
    let vk = match k {
        "Left" => VK_LEFT,
        "Right" => VK_RIGHT,
        "Up" => VK_UP,
        "Down" => VK_DOWN,
        "space" => VK_SPACE,
        "Return" => VK_RETURN,
        "BackSpace" => VK_BACK,
        "Page_Up" => VK_PRIOR,
        "Page_Down" => VK_NEXT,
        "Home" => VK_HOME,
        "End" => VK_END,
        "Delete" => VK_DELETE,
        "Insert" => VK_INSERT,
        "equal" => VK_OEM_PLUS,
        "minus" => VK_OEM_MINUS,
        "comma" => VK_OEM_COMMA,
        "period" => VK_OEM_PERIOD,
        "slash" => VK_OEM_2,
        "semicolon" => VK_OEM_1,
        "apostrophe" => VK_OEM_7,
        "bracketleft" => VK_OEM_4,
        "bracketright" => VK_OEM_6,
        "backslash" => VK_OEM_5,
        "grave" => VK_OEM_3,
        _ if k.len() == 1 => k.as_bytes()[0].to_ascii_uppercase() as u16,
        _ => VK_F1 + k.strip_prefix('F')?.parse::<u16>().ok()?.checked_sub(1)?,
    };
    Some((flags, vk.into()))
}
pub(super) struct Integration {
    available: std::cell::Cell<bool>,
    hwnd: HWND,
    icon: NOTIFYICONDATAW,
    keys: HashMap<i32, (usize, &'static str)>,
    pub(super) failed_keys: Vec<&'static str>,
    pub(super) label: &'static str,
}
impl Integration {
    pub(super) fn start(
        win: &Window,
        cx: &mut Context<Player>,
        enabled: bool,
        keys: Vec<Trigger>,
        icon: usize,
    ) -> Self {
        let raw_window_handle::RawWindowHandle::Win32(h) =
            raw_window_handle::HasWindowHandle::window_handle(win)
                .unwrap()
                .as_raw()
        else {
            unreachable!()
        };
        let hwnd = h.hwnd.get() as HWND;
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY,
            ..Default::default()
        };
        for (d, c) in data.szTip.iter_mut().zip("NeriPlayer".encode_utf16()) {
            *d = c
        }
        let mut this = Self {
            hwnd,
            available: Default::default(),
            icon: data,
            keys: HashMap::new(),
            failed_keys: Vec::new(),
            label: "不可用",
        };
        let (tx, rx) = async_channel::unbounded();
        if std::env::args().nth(1).as_deref() == Some("--autostart") {
            let _ = tx.try_send(Event::Startup);
        }
        unsafe {
            if SetWindowSubclass(hwnd, Some(callback), TRAY as usize, 0) == 0 {
                return this;
            }
            let restart = RegisterWindowMessageW(windows_sys::w!("TaskbarCreated"));
            EVENTS.with(|m| {
                m.borrow_mut().insert(hwnd, (restart, tx));
            });
        }
        this.set_icon(icon);
        this.configure(enabled, keys, false);
        let raw = h.hwnd.get();
        cx.spawn(async move |player, cx| {
            while let Ok(event) = rx.recv().await {
                let hwnd = raw as HWND;
                let action = match event {
                    Event::Startup => Some("startup"),
                    Event::Close => Some("close"),
                    Event::Menu => menu(hwnd),
                    Event::Toggle => Some("toggle_play"),
                    Event::Show => Some("show_window"),
                    Event::Recreate => {
                        let _ = player.update(cx, |p, _| p.shell.as_ref().unwrap().desktop.add());
                        continue;
                    }
                    Event::Key(id, bits) => player
                        .update(cx, |p, _| {
                            let s = p.shell.as_ref().unwrap();
                            if s.recorder.target.is_some() {
                                return None;
                            }
                            s.desktop
                                .keys
                                .get(&id)
                                .filter(|(expected, _)| *expected == bits)
                                .map(|v| v.1)
                        })
                        .ok()
                        .flatten(),
                };
                let Some(action) = action else { continue };
                if player
                    .update(cx, |p, cx| match action {
                        "startup" => {
                            let s = p.shell.as_ref().unwrap();
                            if s.state.prefs.start_hidden && s.desktop.available.get() {
                                unsafe {
                                    ShowWindow(hwnd, SW_HIDE);
                                }
                            }
                        }
                        "close" => {
                            let s = p.shell.as_ref().unwrap();
                            if s.state.prefs.tray && s.desktop.available.get() {
                                unsafe {
                                    ShowWindow(hwnd, SW_HIDE);
                                }
                            } else {
                                p.checkpoint(true);
                                cx.quit();
                            }
                        }
                        "show_window" => unsafe {
                            ShowWindow(
                                hwnd,
                                if IsIconic(hwnd) != 0 {
                                    SW_RESTORE
                                } else {
                                    SW_SHOW
                                },
                            );
                            SetForegroundWindow(hwnd);
                        },
                        "hide" => unsafe {
                            ShowWindow(hwnd, SW_HIDE);
                        },
                        "mini" => p.act(Action::Panel(false), cx),
                        "quit" => {
                            p.checkpoint(true);
                            cx.quit()
                        }
                        _ => p.run_shortcut(action, cx),
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        this
    }
    fn add(&self) {
        self.available
            .set(unsafe { Shell_NotifyIconW(NIM_ADD, &self.icon) } != 0);
        if !self.available.get() {
            eprintln!("NeriPlayer tray unavailable")
        }
    }
    pub(super) fn set_icon(&mut self, index: usize) {
        let mut pixels = appearance::icon_pixels(index, 32).into_raw();
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2)
        }
        unsafe {
            let icon = CreateIcon(
                null_mut(),
                32,
                32,
                1,
                32,
                [0u8; 128].as_ptr(),
                pixels.as_ptr(),
            );
            if icon.is_null() {
                return;
            }
            let old = std::mem::replace(&mut self.icon.hIcon, icon);
            if old.is_null() || Shell_NotifyIconW(NIM_MODIFY, &self.icon) == 0 {
                self.add()
            }
            if !old.is_null() {
                DestroyIcon(old);
            }
        }
    }
    pub(super) fn configure(&mut self, on: bool, keys: Vec<Trigger>, _: bool) {
        self.failed_keys.clear();
        for (id, _) in self.keys.drain() {
            unsafe {
                UnregisterHotKey(self.hwnd, id);
            }
        }
        if !on {
            self.label = "已关闭";
            return;
        }
        for (i, key) in keys.iter().enumerate() {
            let Some((flags, vk)) = chord(&key.key) else {
                self.failed_keys.push(key.id);
                continue;
            };
            let id = BASE + i as i32;
            if unsafe { RegisterHotKey(self.hwnd, id, flags | MOD_NOREPEAT, vk) } != 0 {
                self.keys
                    .insert(id, (((vk << 16) | flags) as usize, key.id));
            } else {
                self.failed_keys.push(key.id);
            }
        }
        self.label = if keys.is_empty() {
            "未设置键盘组合"
        } else if self.keys.len() == keys.len() {
            "已绑定"
        } else if self.keys.is_empty() {
            "注册失败"
        } else {
            "部分已绑定"
        };
    }
}
impl Drop for Integration {
    fn drop(&mut self) {
        self.configure(false, vec![], false);
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.icon);
            if !self.icon.hIcon.is_null() {
                DestroyIcon(self.icon.hIcon);
            }
            RemoveWindowSubclass(self.hwnd, Some(callback), TRAY as usize);
        }
        EVENTS.with(|m| {
            m.borrow_mut().remove(&self.hwnd);
        });
    }
}
fn menu(hwnd: HWND) -> Option<&'static str> {
    unsafe {
        let popup = CreatePopupMenu();
        if popup.is_null() {
            return None;
        }
        for (i, (_, label)) in MENU.iter().enumerate() {
            let text: Vec<_> = label.encode_utf16().chain([0]).collect();
            AppendMenuW(popup, MF_STRING, i + 1, text.as_ptr());
        }
        let mut pos = POINT::default();
        GetCursorPos(&mut pos);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            popup,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pos.x,
            pos.y,
            0,
            hwnd,
            null_mut(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(popup);
        MENU.get((id as usize).checked_sub(1)?).map(|v| v.0)
    }
}

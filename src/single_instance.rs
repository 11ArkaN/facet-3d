//! Single-instance Windows Named Pipe IPC.
//! When the user double-clicks another .glb file in Windows Explorer while Facet
//! is already running, the newly spawned process sends the path over the pipe
//! and exits immediately so the existing window switches models instantaneously.

use std::path::PathBuf;

#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::thread;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING,
        PIPE_ACCESS_INBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    const PIPE_NAME: &str = r"\\.\pipe\FacetGLBViewerSingleInstanceV1";

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Tries to send a file path (or empty string to focus) to an already-running instance.
    /// Returns true if an existing instance accepted the message.
    pub fn try_forward_to_existing(path: Option<&PathBuf>) -> bool {
        let wide = to_wide(PIPE_NAME);
        unsafe {
            let handle = CreateFileW(
                wide.as_ptr(),
                GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return false;
            }
            let payload = path
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let bytes = payload.as_bytes();
            let mut written = 0u32;
            let _ = WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            );
            CloseHandle(handle);
            true
        }
    }

    /// Spawns a background listener thread that forwards incoming double-clicked
    /// file paths directly into the main winit event loop.
    pub fn start_listener<F>(on_open: F)
    where
        F: Fn(Option<PathBuf>) + Send + 'static,
    {
        thread::spawn(move || {
            let wide = to_wide(PIPE_NAME);
            loop {
                unsafe {
                    let pipe = CreateNamedPipeW(
                        wide.as_ptr(),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        4,
                        4096,
                        4096,
                        0,
                        std::ptr::null(),
                    );
                    if pipe == INVALID_HANDLE_VALUE {
                        thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }
                    let connected = ConnectNamedPipe(pipe, std::ptr::null_mut());
                    if connected != 0 || windows_sys::Win32::Foundation::GetLastError() == 535 {
                        let mut buf = vec![0u8; 4096];
                        let mut read_bytes = 0u32;
                        let ok = ReadFile(
                            pipe,
                            buf.as_mut_ptr(),
                            buf.len() as u32,
                            &mut read_bytes,
                            std::ptr::null_mut(),
                        );
                        if ok != 0 {
                            let s = String::from_utf8_lossy(&buf[..read_bytes as usize])
                                .trim()
                                .to_string();
                            if s.is_empty() {
                                on_open(None);
                            } else {
                                on_open(Some(PathBuf::from(s)));
                            }
                        }
                        DisconnectNamedPipe(pipe);
                    }
                    CloseHandle(pipe);
                }
            }
        });
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;
    pub fn try_forward_to_existing(_path: Option<&PathBuf>) -> bool {
        false
    }
    pub fn start_listener<F>(_on_open: F)
    where
        F: Fn(Option<PathBuf>) + Send + 'static,
    {
    }
}

pub fn try_forward_to_existing(path: Option<&PathBuf>) -> bool {
    imp::try_forward_to_existing(path)
}

pub fn start_listener<F>(on_open: F)
where
    F: Fn(Option<PathBuf>) + Send + 'static,
{
    imp::start_listener(on_open)
}

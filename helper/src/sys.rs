//! Safe stdout/stderr helpers for a GUI-subsystem executable (no console window).
//! Only Windows needs special handling; other targets write normally.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    type Handle = *mut c_void;

    const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;

    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
        fn GetStdHandle(n_std_handle: u32) -> Handle;
        fn SetStdHandle(n_std_handle: u32, h_handle: Handle) -> i32;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: Handle,
        ) -> Handle;
    }

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(h_wnd: Handle, lp_text: *const u16, lp_caption: *const u16, u_type: u32) -> i32;
    }

    /// Last resort when no window can be created (e.g. no OpenGL driver).
    pub fn error_box(text: &str) {
        const MB_ICONERROR: u32 = 0x10;
        let (text, caption) = (wide(text), wide("BongoDJ"));
        unsafe {
            MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), MB_ICONERROR);
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_device(name: &str) -> Handle {
        let wide = wide(name);
        unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        }
    }

    fn handle_is_invalid(handle: Handle) -> bool {
        handle.is_null() || handle as isize == -1
    }

    /// Attach to the calling terminal (if any) and make sure stdout/stderr are
    /// usable. Existing redirected handles (e.g. `> out.txt`) are preserved.
    pub fn attach_parent_console() {
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
        for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let current = unsafe { GetStdHandle(which) };
            if handle_is_invalid(current) {
                let console = open_device("CONOUT$");
                if !handle_is_invalid(console) {
                    unsafe {
                        SetStdHandle(which, console);
                    }
                }
            }
        }
    }

    /// GUI mode: silence stdout/stderr so print macros can never fail or leak
    /// into the terminal that launched the app.
    pub fn silence_stdio() {
        let nul = open_device("NUL");
        if handle_is_invalid(nul) {
            return;
        }
        for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            unsafe {
                SetStdHandle(which, nul);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn attach_parent_console() {}
    pub fn silence_stdio() {}
    pub fn error_box(_text: &str) {}
}

pub fn attach_parent_console() {
    imp::attach_parent_console();
}

pub fn silence_stdio() {
    imp::silence_stdio();
}

pub fn error_box(text: &str) {
    imp::error_box(text);
}

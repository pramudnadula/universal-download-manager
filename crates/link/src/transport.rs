//! How the host reaches the app. Only the same system user can connect.

pub use system::{Listener, connect};

#[cfg(unix)]
mod system {
    use std::{
        io,
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::{Path, PathBuf},
    };
    use tokio::net::{UnixListener, UnixStream};

    pub struct Listener {
        socket: UnixListener,
        path: PathBuf,
        user: u32,
    }
    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            std::fs::create_dir_all(folder)?;
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
            if std::os::unix::net::UnixStream::connect(path).is_ok() {
                return Err(io::ErrorKind::AddrInUse.into());
            }
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let socket = UnixListener::bind(path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Self { socket, path: path.into(), user: std::fs::metadata(path)?.uid() })
        }

        pub async fn accept(&mut self) -> io::Result<UnixStream> {
            loop {
                let (s, _) = self.socket.accept().await?;
                if s.peer_cred().is_ok_and(|c| c.uid() == self.user) {
                    return Ok(s);
                }
            }
        }
    }

    pub async fn connect(path: &Path) -> io::Result<UnixStream> {
        UnixStream::connect(path).await
    }
}

#[cfg(windows)]
mod system {
    use std::{ffi::c_void, io, os::windows::io::AsRawHandle, path::Path, ptr, time::Duration};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_PIPE_BUSY, HANDLE, LocalFree},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
                SDDL_REVISION_1, SE_KERNEL_OBJECT,
            },
            GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
            TOKEN_QUERY, TOKEN_USER, TokenUser,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };

    /// Pipes are not files, so the name is made from the path. The app and the
    /// host then meet only when they use the same data folder.
    fn pipe_name(path: &Path) -> String {
        let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
        let hash =
            text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        format!(r"\\.\pipe\{}-{hash:016x}", crate::APP_ID)
    }

    /// Memory that Windows allocated for us.
    struct Local(*mut c_void);
    impl Drop for Local {
        fn drop(&mut self) {
            // SAFETY: every `Local` holds one LocalAlloc result and is freed once.
            unsafe { LocalFree(self.0) };
        }
    }
    struct Open(HANDLE);
    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// # Safety
    /// `sid` must point to a valid security identifier.
    unsafe fn sid_text(sid: PSID) -> io::Result<String> {
        let mut text = ptr::null_mut();
        // SAFETY: the caller gives a valid identifier, and `text` is writable.
        if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let _free = Local(text.cast());
        // SAFETY: Windows returned a string that ends with zero.
        let letters = unsafe {
            let len = (0..).take_while(|&i| *text.add(i) != 0).count();
            std::slice::from_raw_parts(text, len)
        };
        Ok(String::from_utf16_lossy(letters))
    }

    fn current_user() -> io::Result<String> {
        let mut token: HANDLE = ptr::null_mut();
        // SAFETY: `token` is writable and closed by `Open`.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Open(token);
        // u64 keeps the memory aligned for TOKEN_USER. An identifier is at most
        // 68 bytes, so 256 bytes are enough.
        let mut data = [0u64; 32];
        let mut used = 0;
        // SAFETY: the size given is the size of `data`.
        let ok = unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                data.as_mut_ptr().cast(),
                std::mem::size_of_val(&data) as u32,
                &mut used,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Windows filled `data` with a TOKEN_USER that points into it.
        unsafe { sid_text((*data.as_ptr().cast::<TOKEN_USER>()).User.Sid) }
    }

    fn owner(pipe: HANDLE) -> io::Result<String> {
        let (mut sid, mut descriptor): (PSID, PSECURITY_DESCRIPTOR) = (ptr::null_mut(), ptr::null_mut());
        // SAFETY: all pointers are writable, and the unused ones may be null.
        let code = unsafe {
            GetSecurityInfo(
                pipe,
                SE_KERNEL_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &mut sid,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut descriptor,
            )
        };
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        let _free = Local(descriptor);
        // SAFETY: `sid` points into the descriptor, which is still alive.
        unsafe { sid_text(sid) }
    }

    /// Owned by this user, and open to nobody else.
    fn create(name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let user = current_user()?;
        let rule: Vec<u16> = format!("O:{user}D:P(A;;GA;;;{user})").encode_utf16().chain([0]).collect();
        let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: `rule` ends with zero and `descriptor` is writable.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                rule.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let descriptor = Local(descriptor);
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        // SAFETY: the attributes and their descriptor live until the call ends.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
        }
    }

    pub struct Listener {
        name: String,
        next: NamedPipeServer,
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let name = pipe_name(path);
            // Fails if any other program already uses the name.
            Ok(Self { next: create(&name, true)?, name })
        }

        pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
            if let Err(e) = self.next.connect().await {
                let _ = self.next.disconnect();
                return Err(e);
            }
            // The next place must exist before this one is handed over.
            let next = create(&self.name, false)?;
            Ok(std::mem::replace(&mut self.next, next))
        }
    }

    pub async fn connect(path: &Path) -> io::Result<NamedPipeClient> {
        let name = pipe_name(path);
        let mut tries = 0;
        let pipe = loop {
            match ClientOptions::new().open(&name) {
                // Another extension is connecting at this moment.
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && tries < 40 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                other => break other?,
            }
        };
        // Another user could have taken the name before the app started. They
        // cannot make this user its owner, so links are never sent to them.
        if owner(pipe.as_raw_handle())? != current_user()? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(pipe)
    }
}

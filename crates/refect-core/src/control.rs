//! The local channel between Refect and `refect-cli`: one JSON line each way per connection.

use std::io::{BufRead, BufReader, Error, ErrorKind, Result, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows_pipe as system;

pub use system::Listener;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(4);

/// Sends one line to the running Refect and gives back its answer.
pub fn request(line: &str) -> Result<String> {
    exchange(system::connect()?, line)
}

fn exchange(mut stream: system::Stream, line: &str) -> Result<String> {
    let line = format!("{line}\n");
    let (answer, answered) = channel();
    thread::Builder::new().name("refect-ctl-request".into()).spawn(move || {
        let mut response = String::new();
        let read = stream.write_all(line.as_bytes()).and_then(|()| BufReader::new(stream).read_line(&mut response));
        let _ = answer.send(read.map(|_| response));
    })?;
    let response = answered.recv_timeout(ANSWER_TIMEOUT).map_err(|_| Error::from(ErrorKind::TimedOut))??;
    if response.is_empty() { Err(ErrorKind::UnexpectedEof.into()) } else { Ok(response) }
}

/// Answers clients on its own thread until dropped.
pub struct Server {
    stopping: Arc<AtomicBool>,
    address: system::Address,
    thread: Option<thread::JoinHandle<()>>,
}

impl Server {
    /// Answers every connection with `answer`, and calls `failed` when listening ends by itself.
    pub fn start(
        listener: Listener,
        answer: impl Fn(&str) -> String + Send + Sync + 'static,
        failed: impl FnOnce(Error) + Send + 'static,
    ) -> Result<Server> {
        let stopping = Arc::new(AtomicBool::new(false));
        let address = listener.address().clone();
        let stop = stopping.clone();
        let thread = thread::Builder::new().name("refect-ctl".into()).spawn(move || {
            if let Err(e) = serve(listener, answer, &stop) {
                failed(e);
            }
        })?;
        Ok(Server { stopping, address, thread: Some(thread) })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else { return };
        // The listener wakes for one more client, and then sees that it should stop.
        match system::connect_to(&self.address) {
            Err(e) if !thread.is_finished() => eprintln!("refect: the control channel was not stopped: {e}"),
            _ if thread.join().is_err() => eprintln!("refect: the control thread panicked"),
            _ => {}
        }
    }
}

fn serve(mut listener: Listener, answer: impl Fn(&str) -> String + Send + Sync + 'static, stopping: &AtomicBool) -> Result<()> {
    let answer = Arc::new(answer);
    loop {
        let stream = listener.accept()?;
        if stopping.load(Ordering::Acquire) {
            return Ok(());
        }
        let answer = answer.clone();
        thread::Builder::new().name("refect-ctl-client".into()).spawn(move || {
            if let Err(e) = reply(stream, &*answer) {
                eprintln!("refect: a control request was not answered: {e}");
            }
        })?;
    }
}

fn reply(stream: system::Stream, answer: &dyn Fn(&str) -> String) -> Result<()> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(());
    }
    let mut stream = reader.into_inner();
    stream.write_all((answer(&line) + "\n").as_bytes())?;
    system::finish(stream)
}

#[cfg(unix)]
mod unix {
    use std::io::{Error, ErrorKind, Result};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;

    pub type Address = PathBuf;
    pub type Stream = std::os::unix::net::UnixStream;

    /// `$XDG_RUNTIME_DIR/refect.sock`, or a per-user path in `/tmp`; always that on macOS, where it alone keeps Refect single.
    fn path() -> PathBuf {
        match std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty() && !cfg!(target_os = "macos")) {
            Some(dir) => PathBuf::from(dir).join("refect.sock"),
            None => PathBuf::from(format!("/tmp/refect-{}.sock", unsafe { libc::getuid() })),
        }
    }

    pub fn connect() -> Result<Stream> {
        connect_to(&path())
    }

    pub fn connect_to(address: &Address) -> Result<Stream> {
        Stream::connect(address)
    }

    pub struct Listener {
        socket: UnixListener,
        address: Address,
    }

    impl Listener {
        /// Fails with `AddrInUse` while another Refect answers.
        pub fn bind() -> Result<Listener> {
            Listener::bind_at(path())
        }

        pub(super) fn bind_at(address: Address) -> Result<Listener> {
            match Stream::connect(&address) {
                Ok(_) => return Err(Error::from(ErrorKind::AddrInUse)),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) if e.kind() == ErrorKind::ConnectionRefused => std::fs::remove_file(&address)?,
                Err(e) => return Err(e),
            }
            let socket = UnixListener::bind(&address)?;
            std::fs::set_permissions(&address, std::fs::Permissions::from_mode(0o600))?;
            Ok(Listener { socket, address })
        }

        pub fn accept(&mut self) -> Result<Stream> {
            self.socket.accept().map(|(stream, _)| stream)
        }

        pub fn address(&self) -> &Address {
            &self.address
        }
    }

    pub fn finish(_: Stream) -> Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
mod windows_pipe {
    use std::fs::{File, OpenOptions};
    use std::io::{Error, ErrorKind, Result};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree,
    };
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, WaitNamedPipeW,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{HSTRING, PWSTR};

    pub type Address = String;
    pub type Stream = File;

    const BUFFER: u32 = 64 * 1024;
    const BUSY_WAIT_MS: u32 = 2_000;

    /// The current user's security identifier, as text.
    fn user_sid() -> Result<String> {
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
            let token = OwnedHandle::from_raw_handle(token.0);
            let mut user = [0u64; 32];
            let size = size_of_val(&user) as u32;
            GetTokenInformation(HANDLE(token.as_raw_handle()), TokenUser, Some(user.as_mut_ptr().cast()), size, &mut 0)?;
            let mut text = PWSTR::null();
            ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
            let sid = text.to_string();
            LocalFree(Some(HLOCAL(text.0.cast())));
            sid.map_err(Error::other)
        }
    }

    fn pipe_name(sid: &str) -> String {
        format!(r"\\.\pipe\refect-{sid}")
    }

    pub fn connect() -> Result<Stream> {
        connect_to(&pipe_name(&user_sid()?))
    }

    pub fn connect_to(name: &Address) -> Result<Stream> {
        loop {
            let opened = OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(name);
            match opened {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                    if !unsafe { WaitNamedPipeW(&HSTRING::from(name), BUSY_WAIT_MS) }.as_bool() {
                        return Err(Error::last_os_error());
                    }
                }
                opened => return opened,
            }
        }
    }

    pub struct Listener {
        name: String,
        sid: String,
        /// The instance the next client connects to.
        next: File,
    }

    impl Listener {
        /// Fails with `AddrInUse` while another Refect answers.
        pub fn bind() -> Result<Listener> {
            let sid = user_sid()?;
            Listener::bind_at(pipe_name(&sid), sid)
        }

        pub(super) fn bind_at(name: String, sid: String) -> Result<Listener> {
            let next = instance(&name, &sid, true).map_err(|e| match e.raw_os_error() {
                Some(code) if code == ERROR_ACCESS_DENIED.0 as i32 => Error::from(ErrorKind::AddrInUse),
                _ => e,
            })?;
            Ok(Listener { name, sid, next })
        }

        pub fn accept(&mut self) -> Result<Stream> {
            if let Err(e) = unsafe { ConnectNamedPipe(HANDLE(self.next.as_raw_handle()), None) } {
                let early = [ERROR_PIPE_CONNECTED, ERROR_NO_DATA].iter().any(|code| e.code() == code.to_hresult());
                if !early {
                    return Err(e.into());
                }
            }
            let next = instance(&self.name, &self.sid, false)?;
            Ok(std::mem::replace(&mut self.next, next))
        }

        pub fn address(&self) -> &Address {
            &self.name
        }
    }

    /// One end of the pipe that only this user may open.
    fn instance(name: &str, sid: &str, first: bool) -> Result<File> {
        unsafe {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            let rules = HSTRING::from(format!("D:P(A;;GA;;;{sid})"));
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&rules, SDDL_REVISION_1, &mut descriptor, None)?;
            let security = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let access = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
            let pipe = CreateNamedPipeW(
                &HSTRING::from(name),
                access,
                PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                Some(&security),
            );
            let error = Error::last_os_error();
            LocalFree(Some(HLOCAL(descriptor.0)));
            if pipe.is_invalid() { Err(error) } else { Ok(File::from_raw_handle(pipe.0)) }
        }
    }

    /// Waits until the client has read everything; closing earlier may drop the answer.
    pub fn finish(stream: Stream) -> Result<()> {
        stream.sync_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn address(tag: &str) -> system::Address {
        std::env::temp_dir().join(format!("refect-test-{}-{tag}.sock", std::process::id()))
    }

    #[cfg(unix)]
    fn bind(address: &system::Address) -> Result<Listener> {
        Listener::bind_at(address.clone())
    }

    #[cfg(windows)]
    fn address(tag: &str) -> system::Address {
        format!(r"\\.\pipe\refect-test-{}-{tag}", std::process::id())
    }

    #[cfg(windows)]
    fn bind(address: &system::Address) -> Result<Listener> {
        Listener::bind_at(address.clone(), "OW".into())
    }

    fn start(address: &system::Address, answer: impl Fn(&str) -> String + Send + Sync + 'static) -> Server {
        Server::start(bind(address).unwrap(), answer, |e| panic!("listening ended: {e}")).unwrap()
    }

    #[test]
    fn many_clients_each_get_their_own_long_answer() {
        let address = address("many");
        assert_eq!(system::connect_to(&address).unwrap_err().kind(), ErrorKind::NotFound);
        let _server = start(&address, |line| line.trim().repeat(100_000));
        let clients: Vec<_> = (0..16)
            .map(|i| {
                let address = address.clone();
                thread::spawn(move || {
                    let answer = exchange(system::connect_to(&address).unwrap(), &format!("<{i}>")).unwrap();
                    assert_eq!(answer.trim(), format!("<{i}>").repeat(100_000));
                })
            })
            .collect();
        clients.into_iter().for_each(|client| client.join().unwrap());
    }

    #[test]
    fn a_second_listener_is_refused_and_a_silent_client_does_not_block() {
        let address = address("second");
        let _server = start(&address, |line| line.trim().to_uppercase());
        assert_eq!(bind(&address).err().unwrap().kind(), ErrorKind::AddrInUse);
        let silent = system::connect_to(&address).unwrap();
        assert_eq!(exchange(system::connect_to(&address).unwrap(), "ping").unwrap(), "PING\n");
        drop(silent);
        assert_eq!(exchange(system::connect_to(&address).unwrap(), "again").unwrap(), "AGAIN\n");
    }

    #[test]
    fn a_stopped_server_leaves_its_address_free() {
        let address = address("stopped");
        for _ in 0..3 {
            let server = start(&address, str::to_string);
            assert_eq!(exchange(system::connect_to(&address).unwrap(), "ping").unwrap(), "ping\n");
            drop(server);
            assert!(system::connect_to(&address).is_err());
        }
    }
}

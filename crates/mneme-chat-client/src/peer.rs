//! Checks that a server on this Mac belongs to the user before anything is
//! sent to it.
//!
//! A notes server on `localhost` needs no approval, because it is the user's
//! own program. But a port on `127.0.0.1` or `::1` is shared by every account
//! on the Mac: if the user's server is not running, another account that is
//! logged in at the same time can listen on that port and would receive the
//! meeting and the API key (security audit, run-1). So before each request
//! to a loopback host, Mneme opens a test connection to every address the
//! host resolves to and looks for the server's end of that connection among
//! the processes of the current user. If an address answers and the other
//! end belongs to no process of this user, nothing is sent.
//!
//! The test connection is closed without sending anything. The request
//! itself is then made the usual way.

use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::error::ChatError;

/// How long the server has to accept the test connection.
const ACCEPT_WAIT: Duration = Duration::from_secs(2);

/// Fails with [`ChatError::NotYourServer`] when a process outside the user's
/// account holds `host:port` on this Mac. `host` is a loopback host
/// (`localhost`, `127.*` or `::1`). An address that refuses the connection
/// is skipped: the request itself will fail there in the usual way.
pub(crate) fn check_loopback_server(
    host: &str,
    port: u16,
    connect_timeout: Duration,
) -> Result<(), ChatError> {
    let not_yours = || ChatError::NotYourServer {
        host: format!("{}:{port}", bracketed(host)),
    };
    let addrs: Vec<SocketAddr> = match (host, port).to_socket_addrs() {
        Ok(addrs) => addrs.collect(),
        // The request will report the failure.
        Err(_) => return Ok(()),
    };
    for addr in addrs {
        if !addr.ip().is_loopback() {
            return Err(not_yours());
        }
        let Ok(stream) = TcpStream::connect_timeout(&addr, connect_timeout) else {
            continue;
        };
        let client_port = stream.local_addr().map_err(|_| not_yours())?.port();
        if !owned_peer_appears(addr.port(), client_port) {
            return Err(not_yours());
        }
    }
    Ok(())
}

/// Waits up to [`ACCEPT_WAIT`] for a process of this user to hold the
/// server's end of the connection from `client_port` to `server_port`.
fn owned_peer_appears(server_port: u16, client_port: u16) -> bool {
    let start = Instant::now();
    loop {
        if os::user_holds_connection(server_port, client_port) {
            return true;
        }
        if start.elapsed() >= ACCEPT_WAIT {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn bracketed(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    }
}

#[cfg(target_os = "macos")]
mod os {
    //! The process list through libproc, as `lsof` reads it. Only processes
    //! of the current user are listed, and only they can be inspected
    //! without privileges, which is exactly the set that counts.

    use std::mem::size_of;

    use libc::{c_int, c_void};

    /// `struct socket_fdinfo` from `<sys/proc_info.h>` is 792 bytes, aligned
    /// to 8. The libc crate does not define it, so the three fields used are
    /// read at their offsets in the macOS SDK. The test
    /// `the_server_end_of_a_connection_in_this_process_is_found` fails if
    /// they are wrong.
    const SOCKET_FDINFO_SIZE: usize = 792;
    /// `psi.soi_kind`.
    const OFFSET_KIND: usize = 256;
    /// `psi.soi_proto.pri_tcp.tcpsi_ini.insi_fport`, network byte order.
    const OFFSET_FPORT: usize = 264;
    /// `psi.soi_proto.pri_tcp.tcpsi_ini.insi_lport`, network byte order.
    const OFFSET_LPORT: usize = 268;
    /// `SOCKINFO_TCP`.
    const SOCKINFO_TCP: c_int = 2;
    /// `PROC_UID_ONLY` for `proc_listpids`.
    const PROC_UID_ONLY: u32 = 4;
    /// `PROC_PIDFDSOCKETINFO` for `proc_pidfdinfo`.
    const PROC_PIDFDSOCKETINFO: c_int = 3;

    #[repr(C, align(8))]
    struct SocketFdInfo([u8; SOCKET_FDINFO_SIZE]);

    impl SocketFdInfo {
        fn int_at(&self, offset: usize) -> c_int {
            let bytes: [u8; 4] = self.0[offset..offset + 4].try_into().expect("4 bytes");
            c_int::from_ne_bytes(bytes)
        }

        /// A port field: an `int` holding the port in network byte order.
        fn port_at(&self, offset: usize) -> u16 {
            u16::from_be(self.int_at(offset) as u16)
        }
    }

    /// Whether a process of this user has a TCP socket whose local port is
    /// `server_port` and whose remote port is `client_port`: the server's
    /// end of that connection, once accepted.
    pub(super) fn user_holds_connection(server_port: u16, client_port: u16) -> bool {
        user_pids().into_iter().any(|pid| {
            socket_fds(pid).into_iter().any(|fd| {
                socket_info(pid, fd).is_some_and(|info| {
                    info.int_at(OFFSET_KIND) == SOCKINFO_TCP
                        && info.port_at(OFFSET_LPORT) == server_port
                        && info.port_at(OFFSET_FPORT) == client_port
                })
            })
        })
    }

    fn user_pids() -> Vec<c_int> {
        // SAFETY: getuid cannot fail.
        let uid = unsafe { libc::getuid() };
        let mut capacity = 1024usize;
        loop {
            let mut pids = vec![0 as c_int; capacity];
            let bytes = (pids.len() * size_of::<c_int>()) as c_int;
            // SAFETY: the buffer is `bytes` long and lives for the call.
            let filled = unsafe {
                libc::proc_listpids(
                    PROC_UID_ONLY,
                    uid,
                    pids.as_mut_ptr().cast::<c_void>(),
                    bytes,
                )
            };
            if filled <= 0 {
                return Vec::new();
            }
            let count = filled as usize / size_of::<c_int>();
            // A full buffer may have cut the list short.
            if count < capacity {
                pids.truncate(count);
                pids.retain(|&pid| pid > 0);
                return pids;
            }
            capacity *= 2;
        }
    }

    fn socket_fds(pid: c_int) -> Vec<c_int> {
        let mut capacity = 256usize;
        loop {
            let mut fds = vec![
                libc::proc_fdinfo {
                    proc_fd: 0,
                    proc_fdtype: 0,
                };
                capacity
            ];
            let bytes = (fds.len() * size_of::<libc::proc_fdinfo>()) as c_int;
            // SAFETY: the buffer is `bytes` long and lives for the call.
            let filled = unsafe {
                libc::proc_pidinfo(
                    pid,
                    libc::PROC_PIDLISTFDS,
                    0,
                    fds.as_mut_ptr().cast::<c_void>(),
                    bytes,
                )
            };
            if filled <= 0 {
                return Vec::new();
            }
            let count = filled as usize / size_of::<libc::proc_fdinfo>();
            if count < capacity {
                return fds[..count]
                    .iter()
                    .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32)
                    .map(|fd| fd.proc_fd)
                    .collect();
            }
            capacity *= 2;
        }
    }

    fn socket_info(pid: c_int, fd: c_int) -> Option<SocketFdInfo> {
        let mut info = SocketFdInfo([0; SOCKET_FDINFO_SIZE]);
        // SAFETY: the buffer is SOCKET_FDINFO_SIZE long, as the call expects
        // for PROC_PIDFDSOCKETINFO, and lives for the call.
        let filled = unsafe {
            libc::proc_pidfdinfo(
                pid,
                fd,
                PROC_PIDFDSOCKETINFO,
                (&mut info as *mut SocketFdInfo).cast::<c_void>(),
                SOCKET_FDINFO_SIZE as c_int,
            )
        };
        (filled as usize == SOCKET_FDINFO_SIZE).then_some(info)
    }
}

#[cfg(not(target_os = "macos"))]
mod os {
    /// Mneme ships for macOS only; elsewhere the check passes.
    pub(super) fn user_holds_connection(_server_port: u16, _client_port: u16) -> bool {
        true
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn the_server_end_of_a_connection_in_this_process_is_found() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || listener.accept().unwrap());
        let client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _accepted = server.join().unwrap();
        let client_port = client.local_addr().unwrap().port();

        assert!(os::user_holds_connection(port, client_port));
        // Another connection to the same server is not this one.
        assert!(!os::user_holds_connection(
            port,
            client_port.wrapping_add(1)
        ));
    }

    #[test]
    fn a_server_of_this_user_passes() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        // Like a real server, it keeps a connection open while it waits for
        // a request.
        thread::spawn(move || {
            let mut open = Vec::new();
            for stream in listener.incoming() {
                open.push(stream);
            }
        });
        check_loopback_server("127.0.0.1", port, Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn a_port_nobody_listens_on_is_left_to_the_request() {
        let port = {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.local_addr().unwrap().port()
        };
        check_loopback_server("127.0.0.1", port, Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn a_connection_no_process_of_this_user_accepts_is_refused() {
        // Stands in for another account's server: the kernel completes the
        // connection, but no process of this user ever holds the server's
        // end of it, because nothing calls accept.
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();

        let err = check_loopback_server("127.0.0.1", port, Duration::from_secs(2)).unwrap_err();
        assert_eq!(
            err,
            ChatError::NotYourServer {
                host: format!("127.0.0.1:{port}")
            }
        );
        drop(listener);
    }
}

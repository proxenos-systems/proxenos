// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Which process owns each TCP socket of this machine (`docs/future/0284`): the
//! read behind the daemon's check of who holds the port that the SSH bridge
//! connects to. The rows are plain data on every platform, so that check's tests
//! run on every lane; the read itself is Windows-only.
//!
//! Every row Windows returns is handed on. Two processes can listen on one
//! address there, and a reader that keeps one of them hides the other.

use std::net::SocketAddr;

/// One TCP socket and the process that owns it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TcpRow {
    /// The socket's own end.
    pub local: SocketAddr,
    /// The other end; `None` for a socket that listens.
    pub remote: Option<SocketAddr>,
    /// The owner's process id. Windows gives 0 for a connection that no process
    /// holds any more.
    pub owner_pid: u32,
}

#[cfg(windows)]
pub use windows_read::{tcp_rows_v4, tcp_rows_v6};

#[cfg(windows)]
mod windows_read {
    use std::io;
    use std::mem::{offset_of, size_of};
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};

    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, FALSE, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP_STATE_LISTEN, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
        MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
    };

    use super::TcpRow;

    /// `AF_INET` and `AF_INET6` of `winsock2.h`: windows-sys files them under its
    /// WinSock feature, which this crate needs for nothing else.
    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 23;

    /// How often a table that grew between two calls is asked for again.
    const ATTEMPTS: usize = 8;
    /// Room for sockets opened between the call that gives the size and the next
    /// one, in `u32` units (4 KiB).
    const SPARE_UNITS: usize = 1024;

    /// Every IPv4 socket of this machine. A socket on `[::]` that takes IPv4 too
    /// stands here as well, as `0.0.0.0` (measured on Windows 11, build 26300).
    pub fn tcp_rows_v4() -> io::Result<Vec<TcpRow>> {
        // SAFETY: `MIB_TCPROW_OWNER_PID` is the row of the `AF_INET` table of the
        // class that `owned_rows` asks for, and `table` is where its rows start.
        let rows: Vec<MIB_TCPROW_OWNER_PID> =
            unsafe { owned_rows(AF_INET, offset_of!(MIB_TCPTABLE_OWNER_PID, table)) }?;
        let end = |address: u32, port_field: u32| {
            // The address is in network order in memory, whatever the CPU's order.
            let address = Ipv4Addr::from(address.to_ne_bytes());
            SocketAddr::V4(SocketAddrV4::new(address, port(port_field)))
        };
        Ok(rows
            .iter()
            .map(|row| TcpRow {
                local: end(row.dwLocalAddr, row.dwLocalPort),
                remote: (!listens(row.dwState)).then(|| end(row.dwRemoteAddr, row.dwRemotePort)),
                owner_pid: row.dwOwningPid,
            })
            .collect())
    }

    /// Every IPv6 socket of this machine. A row on `[::]` does not say whether the
    /// socket takes IPv4 too.
    pub fn tcp_rows_v6() -> io::Result<Vec<TcpRow>> {
        // SAFETY: as in `tcp_rows_v4`, for the `AF_INET6` table and its row.
        let rows: Vec<MIB_TCP6ROW_OWNER_PID> =
            unsafe { owned_rows(AF_INET6, offset_of!(MIB_TCP6TABLE_OWNER_PID, table)) }?;
        let end = |address: [u8; 16], port_field: u32, scope: u32| {
            let address = Ipv6Addr::from(address);
            SocketAddr::V6(SocketAddrV6::new(address, port(port_field), 0, scope))
        };
        Ok(rows
            .iter()
            .map(|row| TcpRow {
                local: end(row.ucLocalAddr, row.dwLocalPort, row.dwLocalScopeId),
                remote: (!listens(row.dwState))
                    .then(|| end(row.ucRemoteAddr, row.dwRemotePort, row.dwRemoteScopeId)),
                owner_pid: row.dwOwningPid,
            })
            .collect())
    }

    /// The port of a row: the low 16 bits, in network order. The upper bits may
    /// hold anything.
    fn port(field: u32) -> u16 {
        u16::from_be(field as u16)
    }

    fn listens(state: u32) -> bool {
        state == MIB_TCP_STATE_LISTEN as u32
    }

    /// The rows of one address family's table: all sockets, each with its owner.
    ///
    /// # Safety
    ///
    /// `Row` must be the row type of `family`'s `TCP_TABLE_OWNER_PID_ALL` table, and
    /// `rows_at` the byte offset of the first row in that table.
    unsafe fn owned_rows<Row: Copy>(family: u32, rows_at: usize) -> io::Result<Vec<Row>> {
        // A buffer of `u32` is aligned for every row: they are made of `u32` and bytes.
        const { assert!(align_of::<Row>() <= align_of::<u32>()) };
        let mut buffer: Vec<u32> = Vec::new();
        for _ in 0..ATTEMPTS {
            let room = buffer.len() * size_of::<u32>();
            let mut size = u32::try_from(room).map_err(io::Error::other)?;
            // SAFETY: `buffer` is writable for the `size` bytes that the call is told
            // of (none at first, which asks for the size); `size` is a writable local.
            let status = unsafe {
                GetExtendedTcpTable(
                    buffer.as_mut_ptr().cast(),
                    &mut size,
                    FALSE,
                    family,
                    TCP_TABLE_OWNER_PID_ALL,
                    0,
                )
            };
            match status {
                NO_ERROR => {
                    // The table starts with the number of its rows.
                    let count = buffer.first().map_or(0, |&count| count as usize);
                    let end = count
                        .checked_mul(size_of::<Row>())
                        .and_then(|rows| rows.checked_add(rows_at));
                    if buffer.is_empty() || end.is_none_or(|end| end > room) {
                        return Err(io::Error::other(
                            "Windows gave a TCP table that does not fit its own size",
                        ));
                    }
                    // SAFETY: the call filled the table, the caller names its row type
                    // and the first row's offset, all `count` rows lie inside
                    // `buffer` (checked above), and it is aligned for them.
                    let rows = unsafe {
                        std::slice::from_raw_parts(
                            buffer.as_ptr().byte_add(rows_at).cast::<Row>(),
                            count,
                        )
                    };
                    return Ok(rows.to_vec());
                }
                ERROR_INSUFFICIENT_BUFFER => {
                    buffer = vec![0; size as usize / size_of::<u32>() + SPARE_UNITS];
                }
                code => return Err(io::Error::from_raw_os_error(code as i32)),
            }
        }
        Err(io::Error::other(
            "the TCP table kept growing while it was read",
        ))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::BufRead as _;
    use std::net::{TcpListener, TcpStream};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// Both ends of a connection and its listener are in the table under this
    /// process. Prints how long the accepted end took to appear after the connect
    /// returned: the daemon waits a bounded time for that row.
    #[test]
    fn a_listener_and_both_ends_of_a_connection_are_found_with_their_owner() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let client = TcpStream::connect(at).unwrap();
        let connected = Instant::now();
        let from = client.local_addr().unwrap();

        let row = |local, remote| TcpRow {
            local,
            remote,
            owner_pid: std::process::id(),
        };
        let accepted = row(at, Some(from));
        let rows = loop {
            let rows = tcp_rows_v4().unwrap();
            if rows.contains(&accepted) {
                break rows;
            }
            assert!(
                connected.elapsed() < Duration::from_secs(10),
                "no row for the accepted end: {rows:?}"
            );
        };
        println!("ACCEPTED END SEEN AFTER {:?}", connected.elapsed());
        assert!(rows.contains(&row(at, None)), "the listener: {rows:?}");
        assert!(rows.contains(&row(from, Some(at))), "our end: {rows:?}");
    }

    /// The IPv6 table, on the wildcard address: the one the daemon reads it for.
    #[test]
    fn a_listener_on_the_ipv6_wildcard_is_found_with_its_owner() {
        let listener = TcpListener::bind("[::]:0").unwrap();
        let row = TcpRow {
            local: listener.local_addr().unwrap(),
            remote: None,
            owner_pid: std::process::id(),
        };
        let rows = tcp_rows_v6().unwrap();
        assert!(rows.contains(&row), "{row:?} in {rows:?}");
    }

    /// Two processes listen on one address, which Windows allows when both ask to
    /// share it: the table names both. This test runs itself as the second process.
    #[tokio::test]
    async fn two_processes_on_one_address_are_both_in_the_table() {
        const PORT: &str = "PROXENOS_TCP_TABLE_TEST_PORT";
        const ME: &str = "tcp_table::tests::two_processes_on_one_address_are_both_in_the_table";
        let listen = |port: u16| {
            let socket = tokio::net::TcpSocket::new_v4().unwrap();
            socket.set_reuseaddr(true).unwrap();
            socket.bind(([127, 0, 0, 1], port).into()).unwrap();
            socket.listen(1).unwrap()
        };
        if let Ok(port) = std::env::var(PORT) {
            let _second = listen(port.parse().unwrap());
            println!("LISTENS");
            // Until the first process closes its end.
            let _ = std::io::stdin().read_line(&mut String::new());
            return;
        }

        let first = listen(0);
        let at = first.local_addr().unwrap();
        let mut second = Command::new(std::env::current_exe().unwrap())
            .args([ME, "--exact", "--nocapture"])
            .env(PORT, at.port().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // libtest may print its own words on the same line.
        let listens = std::io::BufReader::new(second.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
            .any(|line| line.contains("LISTENS"));
        let rows = tcp_rows_v4();
        drop(second.stdin.take());
        let ended = second.wait().unwrap();

        assert!(listens, "the second process did not listen: {ended:?}");
        let mut owners: Vec<u32> = rows
            .unwrap()
            .iter()
            .filter(|row| row.local == at && row.remote.is_none())
            .map(|row| row.owner_pid)
            .collect();
        owners.sort_unstable();
        let mut both = [std::process::id(), second.id()];
        both.sort_unstable();
        assert_eq!(owners, both);
    }
}

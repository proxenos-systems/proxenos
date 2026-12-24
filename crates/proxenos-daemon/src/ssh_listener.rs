// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Who holds the loopback port that the SSH bridge connects an admitted stream
//! to (`docs/future/0284`): on Windows any local user can take `127.0.0.1:22`,
//! while sshd is stopped and beside a running one.
//!
//! The trusted holder is the process of the running service named `sshd`, under
//! whatever account its administrator chose. Only an administrator can create a
//! service or change its program. An account's name would be weaker (another
//! process of that account passes) and is not readable: a daemon without
//! elevation may not open another account's process.
//!
//! Two questions, each judged by one function over plain rows, so their tests run
//! on every lane:
//! - [`listeners_verified`]: before anything is spent, does sshd own EVERY
//!   listener that could take the connection? With two on one address Windows
//!   does not say which one gets it.
//! - [`connection_verified`]: does sshd own the other end of the connection just
//!   made? Somebody can bind between the first look and the connect.
//!
//! Both take the service's process id from before and from after the table was
//! read. Unless the two agree, sshd ended in between, and the id may be another
//! process's by now.
//!
//! macOS and Linux have no such service to ask; they are not checked here
//! ([`for_this_platform`] gives nothing).

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use proxenos_ipc::TcpRow;
use tokio::sync::Semaphore;
use tokio::time::timeout_at;
#[cfg(windows)]
use windows_service::{
    service::ServiceAccess,
    service_manager::{ServiceManager, ServiceManagerAccess},
};

/// The one service whose process may hold the port.
#[cfg(windows)]
const SSHD_SERVICE: &str = "sshd";

/// How long one look may take, the wait for its place included, before it counts
/// as unreadable. A look is a few system calls; this bounds a service manager that
/// does not answer, so that a dial ends inside its peer's 30 s.
const LOOK_DEADLINE: Duration = Duration::from_secs(10);

/// How many looks the seat makes at once.
const LOOKS_AT_ONCE: usize = 4;

/// How long the other end of a new connection may take to appear in the table,
/// and the pause between two looks for it.
const ROW_WAIT: Duration = Duration::from_secs(1);
const ROW_PAUSE: Duration = Duration::from_millis(10);

/// Who holds the bridge's port, asked of this machine. Both calls block.
pub(crate) trait PortOwner: Send + Sync {
    /// Before the spend: does sshd own every listener that could take a
    /// connection to `127.0.0.1:port`?
    fn listeners(&self, port: u16) -> Result<(), Unverified>;

    /// After the connect: does sshd own the other end of the connection from
    /// `ours` to `destination`?
    fn connection(&self, destination: SocketAddr, ours: SocketAddr) -> Result<(), Unverified>;
}

/// A [`PortOwner`] and the seat's places to ask it. A clone shares the places.
#[derive(Clone)]
pub(crate) struct PortCheck {
    owner: Arc<dyn PortOwner>,
    places: Arc<Semaphore>,
    deadline: Duration,
}

impl PortCheck {
    pub(crate) fn new(owner: Arc<dyn PortOwner>) -> Self {
        Self {
            owner,
            places: Arc::new(Semaphore::new(LOOKS_AT_ONCE)),
            deadline: LOOK_DEADLINE,
        }
    }

    /// One look, off the async threads. No answer in time is no answer.
    ///
    /// The deadline ends the wait and not the blocking job, which keeps its thread
    /// until Windows answers. So the job holds the place: a service manager that
    /// hangs costs the pool, which the whole daemon shares, no more threads than
    /// there are places, however many streams the peers open.
    async fn look(
        &self,
        ask: impl FnOnce() -> Result<(), Unverified> + Send + 'static,
    ) -> Result<(), Unverified> {
        let until = tokio::time::Instant::now() + self.deadline;
        let place = match timeout_at(until, self.places.clone().acquire_owned()).await {
            Ok(Ok(place)) => place,
            _ => {
                return Err(Unverified::Unreadable(format!(
                    "{LOOKS_AT_ONCE} earlier checks had no answer yet after {:?}",
                    self.deadline
                )));
            }
        };
        let job = tokio::task::spawn_blocking(move || {
            let _place = place;
            ask()
        });
        match timeout_at(until, job).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(e)) => Err(Unverified::Unreadable(format!(
                "the check ended early: {e}"
            ))),
            Err(_) => Err(Unverified::Unreadable(format!(
                "no answer within {:?}",
                self.deadline
            ))),
        }
    }
}

/// The check this platform has: Windows' sshd service, and none elsewhere.
pub(crate) fn for_this_platform() -> Option<PortCheck> {
    #[cfg(windows)]
    return Some(PortCheck::new(Arc::new(SshdService)));
    #[cfg(not(windows))]
    None
}

/// The first look.
pub(crate) async fn check_listeners(check: &PortCheck, port: u16) -> Result<(), Unverified> {
    let owner = check.owner.clone();
    check.look(move || owner.listeners(port)).await
}

/// The second look. The connection's other end may be in the table a moment after
/// the connect returned, so its absence alone is looked at again, up to
/// [`ROW_WAIT`].
pub(crate) async fn check_connection(
    check: &PortCheck,
    destination: SocketAddr,
    ours: SocketAddr,
) -> Result<(), Unverified> {
    let give_up = tokio::time::Instant::now() + ROW_WAIT;
    loop {
        let owner = check.owner.clone();
        match check
            .look(move || owner.connection(destination, ours))
            .await
        {
            Err(Unverified::NoConnection) if tokio::time::Instant::now() < give_up => {
                tokio::time::sleep(ROW_PAUSE).await;
            }
            answer => return answer,
        }
    }
}

/// Asked once as proxd starts serving SSH, so that a person learns of it before the
/// first dial fails: may this proxd ask about the service at all?
pub(crate) async fn warn_at_start(check: PortCheck, port: u16) {
    if let Some(warning) = start_warning(&check_listeners(&check, port).await) {
        tracing::warn!(target: "grants", "{warning}");
    }
}

/// Which answer at the start is worth a warning. Only a refusal by Windows stays
/// for as long as this proxd runs: the right to ask comes with its logon. A
/// service that is down, or a stranger on the port, can be gone at the first dial,
/// and each dial names its own.
fn start_warning(answer: &Result<(), Unverified>) -> Option<&'static str> {
    match answer {
        Err(Unverified::NotAllowed) => Some(
            "mesh SSH: Windows does not let this proxd ask about the sshd service, so it will \
             refuse every SSH connection from the mesh (target_service_unverified). Start proxd \
             from a signed-in session, for example with a task that runs at logon.",
        ),
        _ => None,
    }
}

/// Why the holder of the port is not known to be sshd. For this seat's own log:
/// a peer is never told which process was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unverified {
    /// The service does not run.
    NotRunning,
    /// The service's process changed while the table was read.
    Restarted,
    /// Nothing listens on the port over IPv4.
    NoListener,
    /// The connection's other end is not in the table (yet).
    NoConnection,
    /// Another process owns a socket that must be sshd's.
    OtherOwner { found: u32, sshd: u32 },
    /// This proxd may not ask about the service. By default Windows lets
    /// administrators, services and accounts with an interactive logon ask.
    NotAllowed,
    /// Windows did not answer: the service manager or the table.
    Unreadable(String),
}

impl fmt::Display for Unverified {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => write!(f, "the sshd service is not running"),
            Self::Restarted => write!(f, "the sshd service restarted during the check"),
            Self::NoListener => write!(f, "nothing listens on the port over IPv4"),
            Self::NoConnection => write!(f, "the connection's other end was not found"),
            Self::OtherOwner { found, sshd } => write!(
                f,
                "process {found} holds the port, and the sshd service is process {sshd}"
            ),
            Self::NotAllowed => {
                write!(
                    f,
                    "Windows does not let this proxd ask about the sshd service"
                )
            }
            Self::Unreadable(why) => write!(f, "the check could not be made: {why}"),
        }
    }
}

/// The service's process id, from the answers before and after the table was read.
fn one_process(before: Option<u32>, after: Option<u32>) -> Result<u32, Unverified> {
    match (before, after) {
        // Process 0 is nobody's: the table gives it for a connection without an owner.
        (Some(0) | None, _) | (_, Some(0) | None) => Err(Unverified::NotRunning),
        (Some(before), Some(after)) if before == after => Ok(before),
        _ => Err(Unverified::Restarted),
    }
}

/// A question about `service` that failed, from Windows' error code and its words.
fn service_unanswered(service: &str, code: Option<i32>, words: &str) -> Unverified {
    const ERROR_ACCESS_DENIED: i32 = 5;
    match code {
        Some(ERROR_ACCESS_DENIED) => Unverified::NotAllowed,
        _ => Unverified::Unreadable(format!("the service {service}: {words}")),
    }
}

/// Whether a listener on `ip` could take a connection to `127.0.0.1`. `[::]` could:
/// its row does not say whether the socket takes IPv4 too.
fn takes_ipv4_loopback(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    ip.is_unspecified() || ip == Ipv4Addr::LOCALHOST
}

/// Whether sshd owns every listener that could take a connection to
/// `127.0.0.1:port`, and at least one of them is in the IPv4 table.
fn listeners_verified(
    port: u16,
    before: Option<u32>,
    v4: &[TcpRow],
    v6: &[TcpRow],
    after: Option<u32>,
) -> Result<(), Unverified> {
    let sshd = one_process(before, after)?;
    let could_take = |row: &&TcpRow| {
        row.remote.is_none() && row.local.port() == port && takes_ipv4_loopback(row.local.ip())
    };
    if let Some(other) = v4
        .iter()
        .chain(v6)
        .filter(could_take)
        .find(|row| row.owner_pid != sshd)
    {
        return Err(Unverified::OtherOwner {
            found: other.owner_pid,
            sshd,
        });
    }
    if !v4.iter().any(|row| could_take(&row)) {
        return Err(Unverified::NoListener);
    }
    Ok(())
}

/// Whether sshd owns the other end of the connection from `ours` to
/// `destination`. That end's row has the two addresses the other way round.
fn connection_verified(
    destination: SocketAddr,
    ours: SocketAddr,
    before: Option<u32>,
    v4: &[TcpRow],
    after: Option<u32>,
) -> Result<(), Unverified> {
    let sshd = one_process(before, after)?;
    let mut found = false;
    for row in v4 {
        if row.local == destination && row.remote == Some(ours) {
            if row.owner_pid != sshd {
                return Err(Unverified::OtherOwner {
                    found: row.owner_pid,
                    sshd,
                });
            }
            found = true;
        }
    }
    if found {
        Ok(())
    } else {
        Err(Unverified::NoConnection)
    }
}

/// The sshd service of this machine.
#[cfg(windows)]
struct SshdService;

#[cfg(windows)]
impl PortOwner for SshdService {
    fn listeners(&self, port: u16) -> Result<(), Unverified> {
        listeners_of(SSHD_SERVICE, port)
    }

    fn connection(&self, destination: SocketAddr, ours: SocketAddr) -> Result<(), Unverified> {
        connection_of(SSHD_SERVICE, destination, ours)
    }
}

/// The first question, asked of this machine as it is now: are the listeners on
/// `port` those of `service`?
#[cfg(windows)]
fn listeners_of(service: &str, port: u16) -> Result<(), Unverified> {
    let before = service_process(service)?;
    let v4 = proxenos_ipc::tcp_rows_v4().map_err(table_unreadable)?;
    let v6 = proxenos_ipc::tcp_rows_v6().map_err(table_unreadable)?;
    listeners_verified(port, before, &v4, &v6, service_process(service)?)
}

/// The second question, asked of the connection just made.
#[cfg(windows)]
fn connection_of(
    service: &str,
    destination: SocketAddr,
    ours: SocketAddr,
) -> Result<(), Unverified> {
    let before = service_process(service)?;
    let v4 = proxenos_ipc::tcp_rows_v4().map_err(table_unreadable)?;
    connection_verified(destination, ours, before, &v4, service_process(service)?)
}

/// The process id of `service`, if it runs. An unknown name is an error.
#[cfg(windows)]
fn service_process(service: &str) -> Result<Option<u32>, Unverified> {
    let ask = || {
        ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?
            .open_service(service, ServiceAccess::QUERY_STATUS)?
            .query_status()
    };
    // The crate gives the id for a running service only.
    ask().map(|status| status.process_id).map_err(|e| {
        let code = match &e {
            windows_service::Error::Winapi(io) => io.raw_os_error(),
            _ => None,
        };
        service_unanswered(service, code, &format!("{e:?}"))
    })
}

#[cfg(windows)]
fn table_unreadable(e: std::io::Error) -> Unverified {
    Unverified::Unreadable(format!("the TCP table: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SSHD: u32 = 5184;
    const STRANGER: u32 = 16616;
    const RUNS: Option<u32> = Some(SSHD);

    fn listens(at: &str, owner_pid: u32) -> TcpRow {
        TcpRow {
            local: at.parse().unwrap(),
            remote: None,
            owner_pid,
        }
    }

    fn connected(local: &str, remote: &str, owner_pid: u32) -> TcpRow {
        TcpRow {
            remote: Some(remote.parse().unwrap()),
            ..listens(local, owner_pid)
        }
    }

    fn other(found: u32) -> Result<(), Unverified> {
        Err(Unverified::OtherOwner { found, sshd: SSHD })
    }

    /// Every listener that could take the connection must be sshd's, in both
    /// tables, and one must be in the IPv4 table.
    #[test]
    fn the_first_look_table() {
        let v4_any = listens("0.0.0.0:22", SSHD);
        let v6_any = listens("[::]:22", SSHD);
        type Case<'a> = (&'a str, Vec<TcpRow>, Vec<TcpRow>, Result<(), Unverified>);
        let cases: Vec<Case<'_>> = vec![
            ("sshd alone", vec![v4_any], vec![v6_any], Ok(())),
            ("sshd on IPv4 only", vec![v4_any], vec![], Ok(())),
            (
                "sshd on 127.0.0.1 only",
                vec![listens("127.0.0.1:22", SSHD)],
                vec![],
                Ok(()),
            ),
            (
                "a stranger on 127.0.0.1 beside it",
                vec![v4_any, listens("127.0.0.1:22", STRANGER)],
                vec![v6_any],
                other(STRANGER),
            ),
            (
                "a stranger on the same address, listed last",
                vec![v4_any, listens("0.0.0.0:22", STRANGER)],
                vec![v6_any],
                other(STRANGER),
            ),
            (
                "a stranger on [::], in the IPv6 table only",
                vec![v4_any],
                vec![v6_any, listens("[::]:22", STRANGER)],
                other(STRANGER),
            ),
            (
                "a stranger on 127.0.0.1 written as IPv6",
                vec![v4_any],
                vec![listens("[::ffff:127.0.0.1]:22", STRANGER)],
                other(STRANGER),
            ),
            (
                "a stranger alone",
                vec![listens("127.0.0.1:22", STRANGER)],
                vec![],
                other(STRANGER),
            ),
            ("nobody", vec![], vec![], Err(Unverified::NoListener)),
            (
                "sshd in the IPv6 table only",
                vec![],
                vec![v6_any],
                Err(Unverified::NoListener),
            ),
            (
                "strangers that cannot take it",
                vec![
                    v4_any,
                    listens("127.0.0.1:2222", STRANGER),
                    listens("192.0.2.7:22", STRANGER),
                    connected("127.0.0.1:22", "127.0.0.1:50000", STRANGER),
                ],
                vec![
                    listens("[::1]:22", STRANGER),
                    listens("[::]:2222", STRANGER),
                ],
                Ok(()),
            ),
            (
                "a connection is not a listener",
                vec![connected("127.0.0.1:22", "127.0.0.1:50000", SSHD)],
                vec![],
                Err(Unverified::NoListener),
            ),
        ];
        for (case, v4, v6, expected) in cases {
            assert_eq!(
                listeners_verified(22, RUNS, &v4, &v6, RUNS),
                expected,
                "{case}"
            );
        }
    }

    /// The accepted end of this very connection must be there, and sshd's.
    #[test]
    fn the_second_look_table() {
        let (destination, ours) = ("127.0.0.1:22", "127.0.0.1:50000");
        let our_end = connected(ours, destination, 77);
        let cases = [
            (
                "sshd took it",
                vec![our_end, connected(destination, ours, SSHD)],
                Ok(()),
            ),
            (
                "a stranger took it, sshd listens",
                vec![
                    listens("0.0.0.0:22", SSHD),
                    our_end,
                    connected(destination, ours, STRANGER),
                ],
                other(STRANGER),
            ),
            (
                "two rows for it, one a stranger's",
                vec![
                    connected(destination, ours, SSHD),
                    connected(destination, ours, STRANGER),
                ],
                other(STRANGER),
            ),
            (
                "no process holds it any more",
                vec![connected(destination, ours, 0)],
                other(0),
            ),
            (
                "only our own end is there",
                vec![our_end, listens("0.0.0.0:22", SSHD)],
                Err(Unverified::NoConnection),
            ),
            (
                "sshd holds another client's connection",
                vec![our_end, connected(destination, "127.0.0.1:50001", SSHD)],
                Err(Unverified::NoConnection),
            ),
        ];
        for (case, rows, expected) in cases {
            assert_eq!(
                connection_verified(
                    destination.parse().unwrap(),
                    ours.parse().unwrap(),
                    RUNS,
                    &rows,
                    RUNS
                ),
                expected,
                "{case}"
            );
        }
    }

    /// Both looks need one running process, the same before and after the table
    /// was read. The rows are good for either process here.
    #[test]
    fn a_service_that_stopped_or_restarted_during_a_look_refuses() {
        use Unverified::{NotRunning, Restarted};
        let cases = [
            (RUNS, RUNS, Ok(())),
            (None, None, Err(NotRunning)),
            (None, RUNS, Err(NotRunning)),
            (RUNS, None, Err(NotRunning)),
            (Some(0), Some(0), Err(NotRunning)),
            (RUNS, Some(STRANGER), Err(Restarted)),
        ];
        let (destination, ours) = ("127.0.0.1:22", "127.0.0.1:50000");
        for (before, after, expected) in cases {
            for owner in [before, after].into_iter().flatten() {
                let v4 = [
                    listens("0.0.0.0:22", owner),
                    connected(destination, ours, owner),
                ];
                assert_eq!(
                    listeners_verified(22, before, &v4, &[], after),
                    expected.clone(),
                    "listeners: {before:?} then {after:?}"
                );
                assert_eq!(
                    connection_verified(
                        destination.parse().unwrap(),
                        ours.parse().unwrap(),
                        before,
                        &v4,
                        after
                    ),
                    expected.clone(),
                    "connection: {before:?} then {after:?}"
                );
            }
        }
        assert_eq!(
            listeners_verified(22, None, &[], &[], None),
            Err(NotRunning)
        );
    }

    /// What the seat's log says for each.
    #[test]
    fn each_reason_reads_as_a_sentence() {
        use Unverified::*;
        let cases = [
            (NotRunning, "the sshd service is not running"),
            (Restarted, "the sshd service restarted during the check"),
            (NoListener, "nothing listens on the port over IPv4"),
            (NoConnection, "the connection's other end was not found"),
            (
                OtherOwner { found: 7, sshd: 9 },
                "process 7 holds the port, and the sshd service is process 9",
            ),
            (
                NotAllowed,
                "Windows does not let this proxd ask about the sshd service",
            ),
            (
                Unreadable("the TCP table: no".to_owned()),
                "the check could not be made: the TCP table: no",
            ),
        ];
        for (why, text) in cases {
            assert_eq!(why.to_string(), text);
        }
    }

    /// Only "access denied" means that this proxd may not ask.
    #[test]
    fn only_access_denied_reads_as_not_allowed() {
        let unanswered = |code| service_unanswered("sshd", code, "words");
        assert_eq!(unanswered(Some(5)), Unverified::NotAllowed);
        for code in [Some(1060), Some(0), None] {
            assert_eq!(
                unanswered(code),
                Unverified::Unreadable("the service sshd: words".to_owned()),
                "{code:?}"
            );
        }
    }

    /// The start warns when Windows does not let proxd ask, and only then.
    #[test]
    fn the_start_warns_only_when_windows_does_not_let_proxd_ask() {
        use Unverified::*;
        let warning = start_warning(&Err(NotAllowed)).expect("a warning");
        assert_eq!(
            warning,
            "mesh SSH: Windows does not let this proxd ask about the sshd service, so it will refuse every SSH connection from the mesh (target_service_unverified). Start proxd from a signed-in session, for example with a task that runs at logon."
        );
        for quiet in [
            Ok(()),
            Err(NotRunning),
            Err(Restarted),
            Err(NoListener),
            Err(NoConnection),
            other(STRANGER),
            Err(Unreadable("the service sshd: words".to_owned())),
        ] {
            assert_eq!(start_warning(&quiet), None, "{quiet:?}");
        }
    }

    /// An owner whose answers about a connection are scripted: the last one stays.
    struct Scripted(std::sync::Mutex<Vec<Result<(), Unverified>>>);

    impl PortOwner for Scripted {
        fn listeners(&self, _: u16) -> Result<(), Unverified> {
            unreachable!("the second look asks about a connection only")
        }

        fn connection(&self, _: SocketAddr, _: SocketAddr) -> Result<(), Unverified> {
            let mut answers = self.0.lock().unwrap();
            if answers.len() > 1 {
                answers.remove(0)
            } else {
                answers[0].clone()
            }
        }
    }

    /// The second look waits for a row that is late, for a second and no longer,
    /// and for nothing else. The clock is paused: it moves with the sleeps.
    #[tokio::test(start_paused = true)]
    async fn a_late_row_is_waited_for_and_any_other_answer_stands_at_once() {
        use Unverified::NoConnection;
        let late = |times: usize| {
            let mut answers = vec![Err(NoConnection); times];
            answers.push(Ok(()));
            answers
        };
        // (answers in turn, the result, the least and most time it takes in ms)
        let cases = [
            ("there at once", vec![Ok(())], Ok(()), 0, 0),
            ("a little late", late(3), Ok(()), 30, 60),
            (
                "never there",
                vec![Err(NoConnection)],
                Err(NoConnection),
                1000,
                1100,
            ),
            (
                "a stranger's",
                vec![other(STRANGER), Ok(())],
                other(STRANGER),
                0,
                0,
            ),
        ];
        let at = |port| SocketAddr::from(([127, 0, 0, 1], port));
        for (case, answers, expected, least, most) in cases {
            let check = PortCheck::new(Arc::new(Scripted(std::sync::Mutex::new(answers))));
            let started = tokio::time::Instant::now();
            assert_eq!(
                check_connection(&check, at(22), at(50000)).await,
                expected,
                "{case}"
            );
            let took = started.elapsed().as_millis();
            assert!((least..=most).contains(&took), "{case}: {took} ms");
        }
    }

    /// An owner that does not answer until the test drops the other end of `until`
    /// (a failed assertion drops it too). It counts how often it was asked.
    struct Stuck {
        until: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
        asked: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl PortOwner for Stuck {
        fn listeners(&self, _: u16) -> Result<(), Unverified> {
            self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = self.until.lock().unwrap().recv();
            Ok(())
        }

        fn connection(&self, _: SocketAddr, _: SocketAddr) -> Result<(), Unverified> {
            unreachable!("only the first look is asked here")
        }
    }

    /// Looks that Windows does not answer keep their places after their dials gave
    /// up, so one more dial is refused within its deadline and starts no job; when
    /// Windows answers, the places are free again. On the real clock: a paused one
    /// stands still while a blocking job runs.
    #[tokio::test]
    async fn looks_without_an_answer_keep_their_places_and_the_next_dial_is_refused_in_time() {
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let times_asked = || asked.load(std::sync::atomic::Ordering::SeqCst);
        let (answers, until) = std::sync::mpsc::channel();
        let patient = PortCheck::new(Arc::new(Stuck {
            until: std::sync::Mutex::new(until),
            asked: asked.clone(),
        }));
        let hasty = PortCheck {
            deadline: Duration::from_millis(200),
            ..patient.clone()
        };
        let refused = |answer: Result<(), Unverified>, words: &str| {
            assert!(
                matches!(&answer, Err(Unverified::Unreadable(why)) if why.contains(words)),
                "{words}: {answer:?}"
            );
        };

        for _ in 0..4 {
            refused(check_listeners(&hasty, 22).await, "no answer within 200ms");
        }
        tokio::time::timeout(Duration::from_secs(10), async {
            while times_asked() < 4 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("four jobs are asking");
        let fifth = tokio::time::timeout(Duration::from_secs(10), check_listeners(&hasty, 22))
            .await
            .expect("the wait for a place is inside the deadline");
        refused(fifth, "4 earlier checks had no answer yet after 200ms");

        drop(answers);
        assert_eq!(check_listeners(&patient, 22).await, Ok(()));
        assert_eq!(times_asked(), 5, "the refused dial never asked");
    }

    /// Listeners on the addresses and ports that matter, and near misses.
    fn rows(addresses: &'static [&'static str]) -> impl Strategy<Value = Vec<TcpRow>> {
        let row = (
            proptest::sample::select(addresses),
            prop_oneof![3 => Just(22u16), 1 => Just(2222u16)],
            prop_oneof![3 => Just(SSHD), 1 => Just(STRANGER)],
        )
            .prop_map(|(ip, port, owner)| listens(&format!("{ip}:{port}"), owner));
        proptest::collection::vec(row, 0..5)
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 1024, ..ProptestConfig::default() })]

        /// The twin of `the_first_look_table`: it passes exactly when an IPv4 row
        /// could take the connection and every row that could is sshd's.
        #[test]
        fn the_first_look_passes_exactly_when_every_row_that_counts_is_sshds(
            v4 in rows(&["0.0.0.0", "127.0.0.1", "192.0.2.7"]),
            v6 in rows(&["[::]", "[::1]"]),
        ) {
            let counts = |row: &&TcpRow| {
                ["0.0.0.0:22", "127.0.0.1:22", "[::]:22"].contains(&row.local.to_string().as_str())
            };
            let first: Vec<u32> = v4.iter().filter(counts).map(|r| r.owner_pid).collect();
            let second: Vec<u32> = v6.iter().filter(counts).map(|r| r.owner_pid).collect();
            let expected = !first.is_empty() && first.iter().chain(&second).all(|&p| p == SSHD);
            prop_assert_eq!(listeners_verified(22, RUNS, &v4, &v6, RUNS).is_ok(), expected);
        }
    }

    /// The real calls, against a service that every Windows runs (the RPC service)
    /// in the place of sshd: this process's own sockets are not that service's.
    #[cfg(windows)]
    mod on_windows {
        use super::super::*;
        use std::net::{TcpListener, TcpStream};
        use std::time::{Duration, Instant};

        const A_RUNNING_SERVICE: &str = "RpcSs";

        #[test]
        fn a_running_service_has_a_process_and_an_unknown_one_is_refused() {
            let running = service_process(A_RUNNING_SERVICE).unwrap();
            assert!(running.is_some_and(|pid| pid != 0), "{running:?}");
            let unknown = service_process("proxenos-no-such-service");
            assert!(
                matches!(unknown, Err(Unverified::Unreadable(_))),
                "{unknown:?}"
            );
        }

        /// What the first look costs against the real sshd service. Off by default,
        /// with the switch of `tests/integration/sshd_service_live_e2e.rs`: few
        /// machines run that service.
        #[test]
        fn a_hundred_looks_at_the_real_sshd() {
            const SWITCH: &str = "PROXENOS_LIVE_SSHD_TEST";
            if std::env::var(SWITCH).as_deref() != Ok("1") {
                eprintln!(
                    "skipping a_hundred_looks_at_the_real_sshd: set {SWITCH}=1 on a Windows \
                     machine with a running sshd service"
                );
                return;
            }
            let mut took: Vec<Duration> = (0..100)
                .map(|_| {
                    let started = Instant::now();
                    assert_eq!(listeners_of(SSHD_SERVICE, 22), Ok(()));
                    started.elapsed()
                })
                .collect();
            took.sort_unstable();
            println!("100 LOOKS: median {:?}, longest {:?}", took[50], took[99]);
        }

        #[test]
        fn another_process_on_the_port_is_refused_by_both_looks() {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = listener.local_addr().unwrap();
            let refused = Err(Unverified::OtherOwner {
                found: std::process::id(),
                sshd: service_process(A_RUNNING_SERVICE).unwrap().unwrap(),
            });
            assert_eq!(listeners_of(A_RUNNING_SERVICE, at.port()), refused);

            let client = TcpStream::connect(at).unwrap();
            let ours = client.local_addr().unwrap();
            let started = Instant::now();
            let second = loop {
                let answer = connection_of(A_RUNNING_SERVICE, at, ours);
                if answer != Err(Unverified::NoConnection)
                    || started.elapsed() > Duration::from_secs(10)
                {
                    break answer;
                }
            };
            assert_eq!(second, refused);
        }
    }
}

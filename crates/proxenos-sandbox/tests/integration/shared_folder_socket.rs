// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A Unix socket of the host's in a folder shared with a micro-VM: the guest
//! reaches nobody through it. The body that the live tests of the
//! Firecracker and the macOS backend share. Not for Windows: neither the standard
//! library nor tokio makes such a socket there.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{UnixListener, UnixStream};

const NAME: &str = "host.sock";

/// Asks a socket of the guest's own first: without an answer there, a silent
/// shared one would say nothing. Then looks the shared one up and, whatever that
/// gives, connects to it.
const GUEST_PROBE: &str = r#"
const fs = require('fs'), net = require('net');
const ask = (path) => new Promise((done) => {
  const s = net.connect(path);
  s.setTimeout(5000, () => { s.destroy(); done('silent'); });
  s.on('data', (b) => { s.destroy(); done('answered ' + b); });
  s.on('end', () => done('closed'));
  s.on('error', (e) => done(e.code));
});
const look = (path) => {
  try { return fs.statSync(path).isSocket() ? 'a socket' : 'no socket'; }
  catch (e) { return e.code; }
};
const own = '/tmp/own.sock', shared = process.argv[1];
const server = net.createServer((s) => s.end('guest'));
server.listen(own, async () => {
  console.log('own: ' + await ask(own));
  console.log('shared: ' + look(shared) + ', ' + await ask(shared));
  server.close();
});
"#;

/// A listener in the shared folder that answers everybody and counts them.
pub struct HostSocket {
    path: PathBuf,
    contacts: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl HostSocket {
    /// Open to everybody, so that no refusal comes from the file's rights.
    pub fn listen(folder: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt as _;
        let path = folder.join(NAME);
        let listener = UnixListener::bind(&path).expect("bind the host's socket");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o777)).unwrap();
        let contacts = Arc::new(AtomicUsize::new(0));
        let counted = contacts.clone();
        let task = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                counted.fetch_add(1, Ordering::SeqCst);
                let _ = stream.write_all(b"host").await;
            }
        });
        Self {
            path,
            contacts,
            task,
        }
    }

    /// The guest's command, for the folder's place in the guest.
    pub fn guest_probe(guest_folder: &str) -> [String; 4] {
        [
            "/usr/local/bin/node".into(),
            "-e".into(),
            GUEST_PROBE.into(),
            format!("{guest_folder}/{NAME}"),
        ]
    }

    /// Ask from the host's side: the listener is there and answers.
    pub async fn answers_the_host(&self) -> Result<(), String> {
        let ask = async {
            let mut stream = UnixStream::connect(&self.path).await?;
            let mut said = String::new();
            stream.read_to_string(&mut said).await?;
            std::io::Result::Ok(said)
        };
        match tokio::time::timeout(Duration::from_secs(5), ask).await {
            Ok(Ok(said)) if said == "host" => Ok(()),
            other => Err(format!(
                "INSTRUMENT: the host's own socket answers the host: {other:?}"
            )),
        }
    }

    /// Judge what the guest printed, between two answers to the host. `shared` is
    /// what this backend's share gives for the look-up and for the connect.
    pub fn judge(&self, printed: &str, shared: &str) -> Result<(), String> {
        let wanted = format!("own: answered guest\nshared: {shared}\n");
        let contacts = self.contacts.load(Ordering::SeqCst);
        if printed == wanted && contacts == 2 {
            return Ok(());
        }
        Err(format!(
            "the guest printed {printed:?}, wanted {wanted:?}; the host's socket had {contacts} \
             contacts, wanted the test's own 2"
        ))
    }
}

impl Drop for HostSocket {
    fn drop(&mut self) {
        self.task.abort();
    }
}

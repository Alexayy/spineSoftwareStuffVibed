//! Parent-owned editor stdio and private Linux sockets. No file tools.
use crate::{Request, Snapshot, err, protocol, service::Host};
use luma_core::Result;
use luma_document::Document;
#[cfg(target_os = "linux")]
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{BufReader, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
};

#[cfg(target_os = "linux")]
const SESSION_LIFETIME: Duration = Duration::from_secs(60 * 60 * 4);
#[cfg(target_os = "linux")]
const SOCKET: &str = "luma.sock";
#[cfg(target_os = "linux")]
const TOKEN: &str = "capability";

type Exchange = (Request, SyncSender<Result<Snapshot>>);

pub(crate) struct Bridge(pub SyncSender<Exchange>);

impl Bridge {
    pub fn dispatch(&self, req: Request) -> Result<Snapshot> {
        let (send, recv) = mpsc::sync_channel(1);
        self.0
            .send((req, send))
            .map_err(|_| "Editor disconnected".to_owned())?;
        // Do not timeout queued mutations. Only the owner can decide a commit.
        recv.recv().map_err(|_| "Editor disconnected".to_owned())?
    }
}

#[derive(Default)]
struct Control {
    closed: AtomicBool,
    #[cfg(target_os = "linux")]
    client: Mutex<Option<UnixStream>>,
}
impl Control {
    fn stop(&self) {
        self.closed.store(true, Ordering::Release);
        #[cfg(target_os = "linux")]
        if let Ok(mut conn) = self.client.lock()
            && let Some(stream) = conn.take()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// Created only with explicit user consent. Keep this handle for the GUI lifetime.
pub struct LiveSession {
    #[cfg(target_os = "linux")]
    dir: Option<std::path::PathBuf>,
    incoming: Receiver<Exchange>,
    control: Arc<Control>,
}

impl LiveSession {
    /// Creates a fresh owner-only directory. Pre-existing paths are rejected.
    #[cfg(target_os = "linux")]
    pub fn start(dir: &Path) -> Result<Self> {
        DirBuilder::new().mode(0o700).create(dir).map_err(err)?;
        let (send, incoming) = mpsc::sync_channel(1);
        let control = Arc::new(Control::default());
        let result = Self {
            dir: Some(dir.to_owned()),
            incoming,
            control: control.clone(),
        };
        let token = uuid::Uuid::new_v4().into_bytes();
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dir.join(TOKEN))
            .and_then(|mut file| file.write_all(&token))
            .map_err(err)?;
        let listener = UnixListener::bind(dir.join(SOCKET)).map_err(err)?;
        listener.set_nonblocking(true).map_err(err)?;
        let start = Instant::now();
        thread::Builder::new()
            .name("luma-live".into())
            .spawn(move || {
                while !control.closed.load(Ordering::Acquire) && start.elapsed() < SESSION_LIFETIME
                {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let Ok(handle) = stream.try_clone() else {
                                continue;
                            };
                            let Ok(mut client) = control.client.lock() else {
                                break;
                            };
                            if control.closed.load(Ordering::Acquire) {
                                break;
                            }
                            *client = Some(handle);
                            drop(client);
                            let _ = serve_connection(stream, &token, send.clone(), start);
                            if let Ok(mut client) = control.client.lock() {
                                client.take();
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(50))
                        }
                        Err(_) => break,
                    }
                }
                control.stop();
            })
            .map_err(err)?;
        Ok(result)
    }

    /// The launching client owns both pipes. There is no external listener,
    /// workspace root or filesystem capability. Only the original window
    /// polls this queue. Closing its input must never discard an unsaved edit.
    pub fn start_stdio() -> Result<Self> {
        let (send, incoming) = mpsc::sync_channel(1);
        let control = Arc::new(Control::default());
        let worker = control.clone();
        thread::Builder::new()
            .name("luma-live-stdio".into())
            .spawn(move || {
                let result = protocol::serve(
                    Host::Live(Bridge(send)),
                    io::stdin().lock(),
                    io::stdout(),
                    None,
                );
                worker.stop();
                if let Err(e) = result {
                    eprintln!("Live MCP stream closed: {e}");
                }
            })
            .map_err(err)?;
        Ok(Self {
            #[cfg(target_os = "linux")]
            dir: None,
            incoming,
            control,
        })
    }

    pub fn is_closed(&self) -> bool {
        self.control.closed.load(Ordering::Acquire)
    }

    /// Run on the editor thread. Returns true only when a transaction committed.
    pub fn poll(&self, doc: &mut Document) -> bool {
        self.poll_editor(doc, false)
    }

    /// Keep local drags and unkeyed previews out of remote edit transactions.
    /// Reads always reflect the last accepted revision.
    pub fn poll_editor(&self, doc: &mut Document, local_edit_pending: bool) -> bool {
        self.poll_with_view(doc, local_edit_pending).0
    }

    /// Process at most one queued call. Apply the returned view on the same
    /// editor turn, before accepting another edit or processing user input.
    pub fn poll_with_view(
        &self,
        doc: &mut Document,
        local_edit_pending: bool,
    ) -> (bool, Option<crate::PlaybackView>) {
        let Ok((request, reply)) = self.incoming.try_recv() else {
            return (false, None);
        };
        if local_edit_pending && !matches!(&request, Request::Read | Request::Compare) {
            let _ = reply.send(Err(
                "EDITOR_BUSY: finish or cancel the pending local edit".into()
            ));
            return (false, None);
        }
        let view = match &request {
            Request::Show(_, view) => Some(*view),
            _ => None,
        };
        let previous = doc.revision();
        let result = request.execute(doc);
        let view = view.filter(|_| result.is_ok());
        let _ = reply.send(result);
        (previous != doc.revision(), view)
    }
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        self.control.stop();
        #[cfg(target_os = "linux")]
        if let Some(dir) = &self.dir {
            let _ = fs::remove_file(dir.join(SOCKET));
            let _ = fs::remove_file(dir.join(TOKEN));
            let _ = fs::remove_dir(dir);
        }
    }
}

#[cfg(target_os = "linux")]
fn authenticate(stream: &mut impl Read, token: &[u8; 16]) -> Result<()> {
    let mut proof = [0; 16];
    stream.read_exact(&mut proof).map_err(err)?;
    if proof != *token {
        return Err("Access denied".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn serve_connection(
    mut stream: UnixStream,
    token: &[u8; 16],
    tx: SyncSender<Exchange>,
    start: Instant,
) -> Result<()> {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(err)?;
    authenticate(&mut stream, token)?;
    let remain = SESSION_LIFETIME
        .checked_sub(start.elapsed())
        .ok_or("Session expired")?;
    stream.set_read_timeout(Some(remain)).map_err(err)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .map_err(err)?;
    let reader = BufReader::new(stream.try_clone().map_err(err)?);
    protocol::serve(
        Host::Live(Bridge(tx)),
        reader,
        stream,
        Some(start + SESSION_LIFETIME),
    )
}

#[cfg(target_os = "linux")]
fn relay(mut source: impl Read, mut dest: impl Write) -> io::Result<()> {
    // An MCP peer waits for a reply before sending the next request. Forward
    // each available chunk immediately, even when neither end has sent EOF.
    // Avoid bulk io::copy, which can use splice between Linux pipes and sockets.
    let mut chunk = [0; 16 * 1024];
    loop {
        match source.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                dest.write_all(&chunk[..n])?;
                dest.flush()?;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn attach(dir: &Path) -> Result<()> {
    let meta = dir.symlink_metadata().map_err(err)?;
    let uid = rustix::process::getuid().as_raw();
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err("Expected a private Luma session owned by this user".into());
    }
    let token_file = dir.join(TOKEN);
    let meta = token_file.symlink_metadata().map_err(err)?;
    if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o077 != 0 || meta.len() != 16 {
        return Err("Invalid session capability file".into());
    }
    let mut proof = [0; 16];
    File::open(token_file)
        .and_then(|mut file| file.read_exact(&mut proof))
        .map_err(err)?;
    let mut stream = UnixStream::connect(dir.join(SOCKET)).map_err(err)?;
    stream.write_all(&proof).map_err(err)?;
    let mut sender = stream.try_clone().map_err(err)?;
    thread::spawn(move || {
        if let Err(e) = relay(io::stdin().lock(), &mut sender) {
            eprintln!("Live MCP input closed: {e}");
        }
        let _ = sender.shutdown(Shutdown::Write);
    });
    relay(stream, io::stdout().lock()).map_err(err)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use luma_core::Clip;
    use luma_document::{Command, blank};
    use serde_json::{Value, json};
    use std::{io::BufRead, os::fd::OwnedFd};

    #[test]
    fn attached_pipes_reply_before_eof_and_preserve_large_messages() {
        let (input, mut write) = io::pipe().unwrap();
        let (read, output) = io::pipe().unwrap();
        let (client, server) = UnixStream::pair().unwrap();
        let client = File::from(OwnedFd::from(client));
        let server = File::from(OwnedFd::from(server));
        let sender = client.try_clone().unwrap();
        let upstream = thread::spawn(move || relay(input, sender).unwrap());
        let downstream = thread::spawn(move || relay(client, io::BufWriter::new(output)).unwrap());
        let (response, replies) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(read).lines() {
                response.send(line.unwrap()).unwrap();
            }
        });
        let echo = thread::spawn(move || {
            let mut socket = BufReader::new(server);
            for _ in 0..3 {
                let mut line = String::new();
                socket.read_line(&mut line).unwrap();
                socket.get_mut().write_all(line.as_bytes()).unwrap();
            }
        });
        for line in ["initialize", &"x".repeat(128 * 1024), "tools/list"] {
            writeln!(write, "{line}").unwrap();
            assert_eq!(replies.recv_timeout(Duration::from_secs(5)).unwrap(), line);
        }
        drop(write);
        for worker in [upstream, downstream, reader, echo] {
            worker.join().unwrap();
        }
    }

    #[test]
    fn transient_local_edits_prevent_remote_writes_but_allow_reads() {
        let (send, incoming) = mpsc::sync_channel(1);
        let owner = LiveSession {
            #[cfg(target_os = "linux")]
            dir: None,
            incoming,
            control: Default::default(),
        };
        let mut doc = Document::new(blank("Preview"), 0).unwrap();
        let guard = crate::Guard {
            document_id: doc.project().id,
            expected_revision: 0,
        };
        let (reply, recv) = mpsc::sync_channel(1);
        send.send((Request::Edit(guard, crate::Edit::Undo), reply.clone()))
            .unwrap();
        assert!(!owner.poll_editor(&mut doc, true));
        assert!(
            recv.recv()
                .unwrap()
                .err()
                .unwrap()
                .starts_with("EDITOR_BUSY")
        );
        send.send((Request::Read, reply)).unwrap();
        assert!(!owner.poll_editor(&mut doc, true));
        assert_eq!(recv.recv().unwrap().unwrap().revision, 0);
    }

    #[test]
    fn short_or_wrong_capability_is_rejected_before_requests() {
        let secret = uuid::Uuid::new_v4().into_bytes();
        assert!(authenticate(&mut &[0; 16][..], &secret).is_err());
        assert!(authenticate(&mut &secret[..15], &secret).is_err());
    }

    #[test]
    fn live_dispatch_uses_editor_history_and_rejects_stale_and_file_requests() {
        let (send, incoming) = mpsc::sync_channel(1);
        let owner = LiveSession {
            #[cfg(target_os = "linux")]
            dir: None,
            incoming,
            control: Default::default(),
        };
        let mut doc = Document::new(blank("Control"), 0).unwrap();
        let rig = doc.project().rigs[0].id;
        let id = doc.project().id;
        doc.apply(
            0,
            &[Command::AddClip {
                rig,
                clip: Clip::new("UI", 300),
            }],
            false,
        )
        .unwrap();
        let command = Command::AddClip {
            rig,
            clip: Clip::new("MCP", 400),
        };
        let messages = [
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_project"}}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"apply_commands","arguments":{"document_id":id,"expected_revision":0,"commands":[command]}}}),
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"apply_commands","arguments":{"document_id":id,"expected_revision":1,"commands":[command]}}}),
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"save_project"}}),
            json!({"jsonrpc":"2.0","id":5,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"get_history"}}),
            json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"get_motion_metrics","arguments":{"samples":3}}}),
            json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"render_preview","arguments":{"size":32,"overlays":["bones"]}}}),
            json!({"jsonrpc":"2.0","id":9,"method":"resources/list"}),
            json!({"jsonrpc":"2.0","id":10,"method":"resources/read","params":{"uri":"luma://skills/luma-animator"}}),
            json!({"jsonrpc":"2.0","id":11,"method":"resources/read","params":{"uri":"luma://skills/luma-texture-cleanup"}}),
            json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"get_capabilities","arguments":{"skill":"luma-texture-cleanup"}}}),
        ];
        // Tests can pass an already-connected pair even on hosts where creating
        // a named socket is disallowed. The desktop test covers discovery too.
        let (client, server) = UnixStream::pair().unwrap();
        let secret = uuid::Uuid::new_v4().into_bytes();
        let worker = thread::spawn(move || {
            let mut socket = File::from(OwnedFd::from(server));
            authenticate(&mut socket, &secret).unwrap();
            let reader = BufReader::new(socket.try_clone().unwrap());
            protocol::serve(Host::Live(Bridge(send)), reader, socket, None).unwrap();
        });
        let client = thread::spawn(move || {
            let mut socket = File::from(OwnedFd::from(client));
            socket.write_all(&secret).unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut replies = Vec::new();
            for msg in messages {
                writeln!(socket, "{msg}").unwrap();
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let response: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(response["id"], msg["id"]);
                replies.push(response);
            }
            replies
        });
        let mut commits = 0;
        let start = Instant::now();
        while !worker.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(5));
            if owner.poll(&mut doc) {
                commits += 1
            }
            thread::sleep(Duration::from_millis(2));
        }
        worker.join().unwrap();
        let responses = client.join().unwrap();
        assert_eq!(responses[1]["result"]["structuredContent"]["revision"], 1);
        assert_eq!(
            responses[2]["result"]["structuredContent"]["code"],
            "REVISION_CONFLICT"
        );
        assert_eq!(responses[3]["result"]["structuredContent"]["revision"], 2);
        assert_eq!(
            responses[4]["result"]["structuredContent"]["code"],
            "UNKNOWN_TOOL"
        );
        let live = &responses[5]["result"]["tools"].as_array().unwrap();
        assert!(live.iter().any(|t| t["name"] == "draft_motion"));
        assert!(live.iter().all(|t| t["name"] != "export_with_profile"));
        assert_eq!(responses[6]["result"]["structuredContent"]["undo_total"], 2);
        assert_eq!(
            responses[7]["result"]["structuredContent"]["samples"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        let art = &responses[8]["result"]["structuredContent"]["artifact"];
        assert_eq!(art["revision"], 2);
        assert_eq!(responses[9]["result"]["resources"][2]["uri"], art["uri"]);
        let skill = &responses[10]["result"]["contents"][0];
        assert!(
            responses[9]["result"]["resources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["uri"] == skill["uri"])
        );
        assert!(
            skill["text"]
                .as_str()
                .unwrap()
                .contains("name: luma-animator")
        );
        let cleanup = &responses[11]["result"]["contents"][0];
        let from_tool = &responses[12]["result"]["structuredContent"]["skill"];
        assert_eq!(cleanup["uri"], "luma://skills/luma-texture-cleanup");
        assert_eq!(cleanup["text"], from_tool["text"]);
        assert_eq!(from_tool["name"], "luma-texture-cleanup");
        assert_eq!(commits, 1);
        assert_eq!(doc.project().rigs[0].clips[1].name, "MCP");
        doc.undo(2).unwrap();
        assert_eq!(doc.project().rigs[0].clips[0].name, "UI");
        doc.undo(3).unwrap();
        assert!(doc.project().rigs[0].clips.is_empty());
    }
}

//! Direct sync between paired devices over iroh (QUIC, end-to-end encrypted).
//!
//! * `notes/sync/1` — one bidirectional stream per connection carrying length-prefixed
//!   postcard frames: `Hello` (versions of every document), `Updates` (Loro updates),
//!   and blob transfer messages. Only devices listed in the group document may connect.
//! * `notes/pair/1` — joining with a one-time invite code that names the host device and
//!   carries a random token. The QUIC handshake proves the host's identity, the token proves
//!   the joiner was invited.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};
use data_encoding::BASE32_NOPAD;
use iroh::{
    address_lookup::MemoryLookup,
    endpoint::{presets, Connection, RecvStream, SendStream},
    protocol::{AcceptError, ProtocolHandler, Router},
    Endpoint, EndpointAddr, EndpointId,
};
use loro::{ExportMode, VersionVector};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Notify};
use tracing::{debug, info, warn};

use crate::{decode_vv, Core, Origin, GROUP};

pub const SYNC_ALPN: &[u8] = b"notes/sync/1";
pub const PAIR_ALPN: &[u8] = b"notes/pair/1";
const MAX_FRAME: usize = 64 * 1024 * 1024;
const BLOB_CHUNK: usize = 256 * 1024;
const INVITE_TTL: Duration = Duration::from_secs(15 * 60);
const DIAL_INTERVAL: Duration = Duration::from_secs(20);
const CODE_PREFIX: &str = "NP1-";

#[derive(Debug, Serialize, Deserialize)]
enum Msg {
    Hello { name: String, versions: Vec<(String, Vec<u8>)> },
    Updates { doc_id: String, data: Vec<u8> },
    BlobWant { hash: String, offset: u64 },
    BlobChunk { hash: String, offset: u64, data: Vec<u8>, last: bool },
    BlobMissing { hash: String },
}

#[derive(Debug, Serialize, Deserialize)]
struct PairReq {
    token: Vec<u8>,
    name: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct PairResp {
    ok: bool,
    host_name: String,
    group: Vec<u8>,
}

struct Peer {
    conn_id: u64,
    conn: Connection,
    ctl: mpsc::UnboundedSender<Msg>,
}

struct Inflight {
    peer: EndpointId,
    tried: HashSet<EndpointId>,
    /// Last time the request was sent or a chunk arrived; stalled requests are retried.
    progress: Instant,
}

/// A blob request with no chunk for this long is sent again.
const BLOB_STALL: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub(crate) struct SyncHandle {
    inner: Arc<SyncInner>,
}

struct SyncInner {
    core: Core,
    router: Router,
    memory: MemoryLookup,
    peers: Mutex<HashMap<EndpointId, Vec<Peer>>>,
    dialing: Mutex<HashSet<EndpointId>>,
    invites: Mutex<HashMap<Vec<u8>, Instant>>,
    inflight: Mutex<HashMap<String, Inflight>>,
    next_conn: AtomicU64,
    wake: Notify,
}

impl std::fmt::Debug for SyncHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncHandle")
    }
}

/// Resolver for iroh's relay and address-lookup hosts: DNS-over-HTTPS to Cloudflare, Google and
/// Quad9 only. Some home routers and ISPs answer plain DNS queries for the iroh domains with
/// errors or NXDOMAIN (seen on the developer's network), and a fast wrong answer beats the right
/// one. This also avoids reading the system DNS config on Android, which needs a JNI context.
pub fn dns_resolver() -> iroh::dns::DnsResolver {
    use iroh::dns::{DnsResolver, NameserverConfig};
    let servers = ["1.1.1.1", "8.8.8.8", "9.9.9.9", "1.0.0.1", "8.8.4.4", "149.112.112.112"];
    DnsResolver::builder()
        .add_nameserver_configs(servers.iter().map(|ip| NameserverConfig::https(ip.parse().unwrap())))
        .disable_fallback()
        .build()
}

pub(crate) async fn start(core: Core, public_network: bool) -> Result<SyncHandle> {
    let memory = MemoryLookup::new();
    let builder = if public_network {
        Endpoint::builder(presets::N0)
    } else {
        Endpoint::builder(presets::Minimal).relay_mode(iroh::RelayMode::Disabled)
    };
    let endpoint = builder
        .dns_resolver(dns_resolver())
        .secret_key(core.secret())
        .address_lookup(memory.clone())
        .bind()
        .await
        .map_err(|e| anyhow!("bind endpoint: {e}"))?;
    if public_network {
        match iroh_mdns_address_lookup::MdnsAddressLookup::builder().build(endpoint.id()) {
            Ok(mdns) => match endpoint.address_lookup() {
                Ok(services) => {
                    services.add(mdns);
                    info!("mDNS local discovery enabled");
                }
                Err(e) => warn!("failed to register mDNS address lookup: {e}"),
            },
            Err(e) => warn!("mDNS local discovery unavailable: {e}"),
        }
    }
    info!(id = %endpoint.id(), "endpoint bound");

    // The router needs the handlers, the handlers need the handle: fill a slot after spawning.
    let slot: Arc<std::sync::OnceLock<SyncHandle>> = Arc::new(std::sync::OnceLock::new());
    let router = Router::builder(endpoint)
        .accept(SYNC_ALPN, SyncProto(slot.clone()))
        .accept(PAIR_ALPN, PairProto(slot.clone()))
        .spawn();
    let handle = SyncHandle {
        inner: Arc::new(SyncInner {
            core,
            router,
            memory,
            peers: Mutex::new(HashMap::new()),
            dialing: Mutex::new(HashSet::new()),
            invites: Mutex::new(HashMap::new()),
            inflight: Mutex::new(HashMap::new()),
            next_conn: AtomicU64::new(1),
            wake: Notify::new(),
        }),
    };
    let _ = slot.set(handle.clone());
    tokio::spawn(dial_loop(handle.clone()));
    Ok(handle)
}

impl SyncHandle {
    fn endpoint(&self) -> &Endpoint {
        self.inner.router.endpoint()
    }

    pub async fn shutdown(&self) {
        let _ = self.inner.router.shutdown().await;
    }

    /// The endpoint's current address (for tests and diagnostics).
    pub fn addr(&self) -> EndpointAddr {
        self.endpoint().addr()
    }

    /// Teaches this endpoint where a peer can be reached without public discovery.
    pub fn add_peer_addr(&self, addr: EndpointAddr) {
        self.inner.memory.add_endpoint_info(addr);
        self.trust_changed();
    }

    pub fn trust_changed(&self) {
        // drop connections to devices that were removed
        let trusted: HashSet<EndpointId> = self.inner.core.trusted_peers().into_iter().collect();
        self.inner.peers.lock().unwrap().retain(|id, conns| {
            let keep = trusted.contains(id);
            if !keep {
                for c in conns.iter() {
                    c.conn.close(2u32.into(), b"device removed");
                }
            }
            keep
        });
        self.inner.wake.notify_one();
    }

    pub fn online_peers(&self) -> Vec<EndpointId> {
        self.inner.peers.lock().unwrap().keys().copied().collect()
    }

    pub async fn network_changed(&self) {
        self.endpoint().network_change().await;
        self.inner.wake.notify_one();
    }

    pub fn broadcast(&self, doc_id: &str, bytes: &[u8], except: Option<EndpointId>) {
        let peers = self.inner.peers.lock().unwrap();
        for (id, conns) in peers.iter() {
            if Some(*id) == except {
                continue;
            }
            if let Some(p) = conns.first() {
                let _ = p.ctl.send(Msg::Updates { doc_id: doc_id.to_string(), data: bytes.to_vec() });
            }
        }
    }

    // ---------------------------------------------------------------- pairing

    pub fn create_invite(&self) -> Result<String> {
        let mut token = vec![0u8; 16];
        rand::thread_rng().fill_bytes(&mut token);
        let mut invites = self.inner.invites.lock().unwrap();
        invites.retain(|_, t| t.elapsed() < INVITE_TTL);
        invites.insert(token.clone(), Instant::now());
        let mut raw = self.inner.core.device_id().as_bytes().to_vec();
        raw.extend_from_slice(&token);
        Ok(format!("{CODE_PREFIX}{}", BASE32_NOPAD.encode(&raw)))
    }

    fn take_invite(&self, token: &[u8]) -> bool {
        let mut invites = self.inner.invites.lock().unwrap();
        match invites.remove(token) {
            Some(t) => t.elapsed() < INVITE_TTL,
            None => false,
        }
    }

    pub async fn join(&self, code: &str) -> Result<String> {
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let body = code
            .strip_prefix(CODE_PREFIX)
            .ok_or_else(|| anyhow!("это не код приглашения"))?;
        let raw = BASE32_NOPAD
            .decode(body.to_uppercase().as_bytes())
            .map_err(|_| anyhow!("код повреждён"))?;
        if raw.len() != 48 {
            bail!("код повреждён");
        }
        let host = EndpointId::from_bytes(&raw[..32].try_into().unwrap())
            .map_err(|_| anyhow!("код повреждён"))?;
        if host == self.inner.core.device_id() {
            bail!("это код этого же устройства");
        }
        let token = raw[32..].to_vec();
        let conn = tokio::time::timeout(Duration::from_secs(30), self.endpoint().connect(host, PAIR_ALPN))
            .await
            .map_err(|_| anyhow!("устройство не отвечает"))?
            .map_err(|e| anyhow!("не удалось подключиться: {e}"))?;
        let (mut send, mut recv) = conn.open_bi().await?;
        let req = PairReq { token, name: self.inner.core.device_name() };
        write_frame(&mut send, &postcard::to_allocvec(&req)?).await?;
        let resp: PairResp = postcard::from_bytes(&read_frame(&mut recv).await?)?;
        let _ = send.finish();
        conn.close(0u32.into(), b"paired");
        if !resp.ok {
            bail!("код недействителен или устарел — создайте новый");
        }
        self.inner.core.apply_update(GROUP, &resp.group, Origin::Peer(host))?;
        if !self.inner.core.trusted_peers().contains(&host) {
            self.inner.core.add_device(&host, &resp.host_name)?;
        }
        self.inner.core.ensure_self_active()?;
        self.trust_changed();
        Ok(resp.host_name)
    }

    async fn handle_pair(&self, conn: Connection) -> Result<()> {
        let remote = conn.remote_id();
        let (mut send, mut recv) = conn.accept_bi().await?;
        let req: PairReq = postcard::from_bytes(&read_frame(&mut recv).await?)?;
        let ok = self.take_invite(&req.token);
        if ok {
            let name = if req.name.trim().is_empty() { "Устройство".to_string() } else { req.name };
            self.inner.core.add_device(&remote, &name)?;
            self.inner.core.ensure_self_active()?;
            info!(peer = %remote.fmt_short(), "paired new device");
        } else {
            warn!(peer = %remote.fmt_short(), "rejected pairing with invalid token");
        }
        let group = self.inner.core.doc(GROUP)?.export(ExportMode::Snapshot)?;
        let resp = PairResp { ok, host_name: self.inner.core.device_name(), group };
        write_frame(&mut send, &postcard::to_allocvec(&resp)?).await?;
        let _ = send.finish();
        if ok {
            self.trust_changed();
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), conn.closed()).await;
        Ok(())
    }

    // ---------------------------------------------------------------- connections

    async fn dial(&self, peer: EndpointId) -> Result<()> {
        let conn = tokio::time::timeout(Duration::from_secs(20), self.endpoint().connect(peer, SYNC_ALPN))
            .await
            .map_err(|_| anyhow!("timeout"))?
            .map_err(|e| anyhow!("{e}"))?;
        let (send, recv) = conn.open_bi().await?;
        self.run_peer(peer, conn, send, recv).await
    }

    async fn handle_sync(&self, conn: Connection) -> Result<()> {
        let remote = conn.remote_id();
        if !self.inner.core.trusted_peers().contains(&remote) {
            warn!(peer = %remote.fmt_short(), "rejected unpaired device");
            conn.close(1u32.into(), b"not paired");
            return Ok(());
        }
        let (send, recv) = conn.accept_bi().await?;
        self.run_peer(remote, conn, send, recv).await
    }

    async fn run_peer(
        &self,
        peer: EndpointId,
        conn: Connection,
        mut send: SendStream,
        mut recv: RecvStream,
    ) -> Result<()> {
        let conn_id = self.inner.next_conn.fetch_add(1, Ordering::Relaxed);
        let started = Instant::now();
        let mut handshake_ok = false;
        let (ctl_tx, mut ctl_rx) = mpsc::unbounded_channel::<Msg>();
        let (blob_tx, mut blob_rx) = mpsc::channel::<Msg>(4);

        let writer = tokio::spawn(async move {
            loop {
                let msg = tokio::select! {
                    biased;
                    m = ctl_rx.recv() => m,
                    m = blob_rx.recv() => m,
                };
                let Some(msg) = msg else { break };
                let bytes = match postcard::to_allocvec(&msg) {
                    Ok(b) => b,
                    Err(e) => {
                        warn!("encode: {e}");
                        continue;
                    }
                };
                if write_frame(&mut send, &bytes).await.is_err() {
                    break;
                }
            }
            let _ = send.finish();
        });

        let hello = Msg::Hello {
            name: self.inner.core.device_name(),
            versions: self.inner.core.local_versions()?,
        };
        let _ = ctl_tx.send(hello);

        let result: Result<()> = async {
            loop {
                let frame = if handshake_ok {
                    read_frame(&mut recv).await?
                } else {
                    tokio::time::timeout(Duration::from_secs(15), read_frame(&mut recv))
                        .await
                        .map_err(|_| anyhow!("hello timeout"))??
                };
                if !self.inner.core.trusted_peers().contains(&peer) {
                    bail!("device was removed");
                }
                let msg: Msg = postcard::from_bytes(&frame).context("decode frame")?;
                if !handshake_ok {
                    handshake_ok = true;
                    self.inner
                        .peers
                        .lock()
                        .unwrap()
                        .entry(peer)
                        .or_default()
                        .push(Peer { conn_id, conn: conn.clone(), ctl: ctl_tx.clone() });
                    info!(peer = %peer.fmt_short(), conn_id, "peer connected");
                    self.inner.core.devices_changed();
                }
                if let Err(e) = self.handle_msg(peer, msg, &ctl_tx, &blob_tx).await {
                    warn!(peer = %peer.fmt_short(), "message failed: {e:#}");
                }
            }
        }
        .await;

        writer.abort();
        conn.close(0u32.into(), b"bye");
        if handshake_ok {
            {
                let mut peers = self.inner.peers.lock().unwrap();
                if let Some(list) = peers.get_mut(&peer) {
                    list.retain(|p| p.conn_id != conn_id);
                    if list.is_empty() {
                        peers.remove(&peer);
                    }
                }
            }
            self.inner.inflight.lock().unwrap().retain(|_, f| f.peer != peer);
            info!(peer = %peer.fmt_short(), conn_id, "peer disconnected: {:?}", result.as_ref().err());
            self.inner.core.devices_changed();
            if started.elapsed() >= Duration::from_secs(5) {
                self.inner.wake.notify_one();
            }
        } else {
            debug!(peer = %peer.fmt_short(), conn_id, "peer dropped before hello: {:?}", result.as_ref().err());
        }
        Ok(())
    }

    async fn handle_msg(
        &self,
        peer: EndpointId,
        msg: Msg,
        ctl: &mpsc::UnboundedSender<Msg>,
        blob_tx: &mpsc::Sender<Msg>,
    ) -> Result<()> {
        let core = &self.inner.core;
        match msg {
            Msg::Hello { name, versions } => {
                debug!(peer = %peer.fmt_short(), %name, docs = versions.len(), "hello");
                let theirs: HashMap<String, Vec<u8>> = versions.into_iter().collect();
                for (doc_id, local_vv) in core.local_versions()? {
                    let their_vv = theirs.get(&doc_id).and_then(|b| decode_vv(b));
                    if let (Some(t), Some(l)) = (&their_vv, decode_vv(&local_vv)) {
                        if t.includes_vv(&l) {
                            continue;
                        }
                    }
                    if crate::vault::is_vault_doc(&doc_id) {
                        for data in core.vault_packets_for(&doc_id, their_vv.as_ref())? {
                            let _ = ctl.send(Msg::Updates { doc_id: doc_id.clone(), data });
                        }
                        continue;
                    }
                    let from = their_vv.unwrap_or_default();
                    let data = core.doc(&doc_id)?.export(ExportMode::updates(&from))?;
                    let _ = ctl.send(Msg::Updates { doc_id, data });
                }
                self.fetch_blobs();
            }
            Msg::Updates { doc_id, data } => {
                core.apply_update(&doc_id, &data, Origin::Peer(peer))?;
            }
            Msg::BlobWant { hash, offset } => {
                if !core.blobs().has(&hash) {
                    let _ = ctl.send(Msg::BlobMissing { hash });
                    return Ok(());
                }
                let blobs = core.blobs().clone();
                let tx = blob_tx.clone();
                tokio::spawn(async move {
                    let mut off = offset;
                    loop {
                        let (data, last) = match blobs.read_encrypted(&hash, off, BLOB_CHUNK) {
                            Ok(x) => x,
                            Err(e) => {
                                warn!("read blob {hash}: {e}");
                                break;
                            }
                        };
                        let len = data.len() as u64;
                        if tx.send(Msg::BlobChunk { hash: hash.clone(), offset: off, data, last }).await.is_err() {
                            break;
                        }
                        off += len;
                        if last {
                            break;
                        }
                    }
                });
            }
            Msg::BlobChunk { hash, offset, data, last } => {
                match core.blobs().write_part(&hash, offset, &data, last) {
                    Ok(true) => {
                        self.inner.inflight.lock().unwrap().remove(&hash);
                        info!(%hash, "blob received");
                        core.blob_arrived(&hash);
                        self.fetch_blobs();
                    }
                    Ok(false) => {
                        if let Some(f) = self.inner.inflight.lock().unwrap().get_mut(&hash) {
                            f.progress = Instant::now();
                        }
                    }
                    Err(e) => {
                        warn!(%hash, "blob chunk rejected: {e}");
                        let _ = std::fs::remove_file(core.blobs().part_path(&hash));
                        self.inner.inflight.lock().unwrap().remove(&hash);
                    }
                }
            }
            Msg::BlobMissing { hash } => {
                let next = {
                    let mut inflight = self.inner.inflight.lock().unwrap();
                    let Some(f) = inflight.get_mut(&hash) else { return Ok(()) };
                    f.tried.insert(peer);
                    let peers = self.inner.peers.lock().unwrap();
                    let next = peers.keys().find(|p| !f.tried.contains(*p)).copied();
                    match next {
                        Some(n) => {
                            f.peer = n;
                            f.progress = Instant::now();
                            peers.get(&n).and_then(|c| c.first()).map(|c| c.ctl.clone())
                        }
                        None => {
                            inflight.remove(&hash);
                            None
                        }
                    }
                };
                if let Some(tx) = next {
                    let offset = core.blobs().part_len(&hash);
                    let _ = tx.send(Msg::BlobWant { hash, offset });
                }
            }
        }
        Ok(())
    }

    /// Requests every missing attachment that should be on this device.
    pub fn fetch_blobs(&self) {
        let missing = self.inner.core.missing_blobs();
        if missing.is_empty() {
            return;
        }
        let peers = self.inner.peers.lock().unwrap();
        // the newest connection: older ones to the same device may be half-dead
        let Some((peer, conn)) = peers
            .iter()
            .filter_map(|(id, conns)| conns.iter().max_by_key(|c| c.conn_id).map(|c| (*id, c)))
            .max_by_key(|(_, c)| c.conn_id)
        else {
            return;
        };
        let mut inflight = self.inner.inflight.lock().unwrap();
        inflight.retain(|_, f| f.progress.elapsed() < BLOB_STALL);
        for hash in missing {
            if inflight.contains_key(&hash) {
                continue;
            }
            let offset = self.inner.core.blobs().part_len(&hash);
            if conn.ctl.send(Msg::BlobWant { hash: hash.clone(), offset }).is_ok() {
                inflight.insert(hash, Inflight { peer, tried: HashSet::from([peer]), progress: Instant::now() });
            }
        }
    }
}

async fn dial_loop(handle: SyncHandle) {
    let mut consecutive_empty_rounds: u32 = 0;
    loop {
        handle.fetch_blobs();
        let connected: HashSet<EndpointId> = handle.online_peers().into_iter().collect();
        let trusted = handle.inner.core.trusted_peers();
        if !connected.is_empty() || trusted.is_empty() {
            consecutive_empty_rounds = 0;
        } else {
            if consecutive_empty_rounds > 0 {
                handle.endpoint().network_change().await;
            }
            consecutive_empty_rounds = consecutive_empty_rounds.saturating_add(1);
        }
        for peer in trusted {
            if connected.contains(&peer) || !handle.inner.dialing.lock().unwrap().insert(peer) {
                continue;
            }
            let h = handle.clone();
            tokio::spawn(async move {
                if let Err(e) = h.dial(peer).await {
                    debug!(peer = %peer.fmt_short(), "dial failed: {e:#}");
                }
                h.inner.dialing.lock().unwrap().remove(&peer);
            });
        }
        tokio::select! {
            _ = tokio::time::sleep(DIAL_INTERVAL) => {}
            _ = handle.inner.wake.notified() => {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
        if handle.endpoint().is_closed() {
            break;
        }
    }
}

async fn write_frame(send: &mut SendStream, bytes: &[u8]) -> Result<()> {
    let len = u32::try_from(bytes.len()).map_err(|_| anyhow!("frame too large"))?;
    send.write_all(&len.to_be_bytes()).await?;
    send.write_all(bytes).await?;
    Ok(())
}

async fn read_frame(recv: &mut RecvStream) -> Result<Vec<u8>> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        bail!("frame too large: {len}");
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf).await?;
    Ok(buf)
}

#[derive(Debug, Clone)]
struct SyncProto(Arc<std::sync::OnceLock<SyncHandle>>);

impl ProtocolHandler for SyncProto {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let Some(h) = self.0.get() else { return Ok(()) };
        if let Err(e) = h.handle_sync(connection).await {
            debug!("sync connection ended: {e:#}");
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct PairProto(Arc<std::sync::OnceLock<SyncHandle>>);

impl ProtocolHandler for PairProto {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let Some(h) = self.0.get() else { return Ok(()) };
        if let Err(e) = h.handle_pair(connection).await {
            warn!("pairing failed: {e:#}");
        }
        Ok(())
    }
}

#[allow(dead_code)]
fn _assert_vv(_: VersionVector) {}

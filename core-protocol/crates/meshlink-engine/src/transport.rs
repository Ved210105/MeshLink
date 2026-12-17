//! Noise-over-TCP framed transport (2-byte big-endian length prefix per Noise message).

use std::sync::{Arc, Mutex};

use meshlink_crypto::{Handshake, IdentityKeyPair, NoiseSession};
use meshlink_proto::chunk::{split_message, BlobChunker};
use meshlink_proto::limits::{MAX_MESSAGE, MAX_NOISE_MSG};
use meshlink_proto::msg::{types, Rekey};
use meshlink_proto::{Flags, Frame, Message};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;

use crate::compress::{decompress_zstd, maybe_compress_payload};
use crate::EngineError;

/// First byte on a new TCP connection selecting the Noise handshake pattern.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandshakeMode {
    /// 1-RTT reconnect to an already paired peer (`Noise_IK`).
    Ik = 1,
    /// QR-code pairing with one-time 256-bit PSK (`Noise_XXpsk3`).
    XxPsk3 = 2,
    /// Camera-less pairing with 6-digit SAS (`Noise_XX`).
    XxSas = 3,
}

impl HandshakeMode {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Ik),
            2 => Some(Self::XxPsk3),
            3 => Some(Self::XxSas),
            _ => None,
        }
    }
}

/// Write one length-prefixed (`u16` BE) Noise message.
pub async fn write_noise_msg<W: AsyncWrite + Unpin>(
    stream: &mut W,
    msg: &[u8],
) -> Result<(), EngineError> {
    if msg.len() > MAX_NOISE_MSG {
        return Err(EngineError::Crypto(
            meshlink_crypto::CryptoError::CiphertextInvalid(msg.len()),
        ));
    }
    // One write per Noise message keeps the length prefix and body in the same TCP segment.
    let mut buf = Vec::with_capacity(2 + msg.len());
    buf.extend_from_slice(&(msg.len() as u16).to_be_bytes());
    buf.extend_from_slice(msg);
    stream.write_all(&buf).await?;
    Ok(())
}

/// Read one length-prefixed (`u16` BE) Noise message.
pub async fn read_noise_msg<R: AsyncRead + Unpin>(stream: &mut R) -> Result<Vec<u8>, EngineError> {
    let mut len_buf = [0u8; 2];
    stream.read_exact(&mut len_buf).await?;
    let len = u16::from_be_bytes(len_buf) as usize;
    if len == 0 {
        return Err(EngineError::Closed);
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await?;
    Ok(buf)
}

/// Run an initiator handshake (`IK` or `XXpsk3` or `XX`) over `stream`.
pub async fn connect_noise(
    mut stream: TcpStream,
    mode: HandshakeMode,
    mut hs: Handshake,
) -> Result<(NoiseStream, String), EngineError> {
    let _ = stream.set_nodelay(true);
    stream.write_all(&[mode as u8]).await?;
    while !hs.is_finished() {
        if hs.is_my_turn() {
            let msg = hs.write_message(&[])?;
            write_noise_msg(&mut stream, &msg).await?;
        } else {
            let msg = read_noise_msg(&mut stream).await?;
            hs.read_message(&msg)?;
        }
    }
    let sas = hs.sas_code();
    let session = hs.into_transport()?;
    Ok((NoiseStream::new(stream, session), sas))
}

/// Accept a responder handshake on an incoming TCP connection.
/// `is_paired` is called immediately after reading the first `IK` message to reject unpaired keys.
pub async fn accept_noise<F>(
    mut stream: TcpStream,
    local: &IdentityKeyPair,
    active_psk: Option<[u8; 32]>,
    allow_sas: bool,
    is_paired: F,
) -> Result<(NoiseStream, HandshakeMode, String), EngineError>
where
    F: Fn(&[u8; 32]) -> bool,
{
    let _ = stream.set_nodelay(true);
    let mut tag = [0u8; 1];
    stream.read_exact(&mut tag).await?;
    let mode = HandshakeMode::from_u8(tag[0]).ok_or(EngineError::Closed)?;

    let mut hs = match mode {
        HandshakeMode::Ik => Handshake::responder_ik(local)?,
        HandshakeMode::XxPsk3 => {
            let psk = active_psk.ok_or(EngineError::PairingInactive)?;
            Handshake::responder_xxpsk3(local, &psk)?
        }
        HandshakeMode::XxSas => {
            if !allow_sas {
                return Err(EngineError::PairingInactive);
            }
            Handshake::responder_xx(local)?
        }
    };

    let mut checked_ik = false;
    while !hs.is_finished() {
        if hs.is_my_turn() {
            let msg = hs.write_message(&[])?;
            write_noise_msg(&mut stream, &msg).await?;
        } else {
            let msg = read_noise_msg(&mut stream).await?;
            hs.read_message(&msg)?;
            if mode == HandshakeMode::Ik && !checked_ik {
                checked_ik = true;
                let remote_pk = hs.remote_public_key().ok_or(EngineError::UnpairedPeer)?;
                if !is_paired(&remote_pk) {
                    return Err(EngineError::UnpairedPeer);
                }
            }
        }
    }

    let sas = hs.sas_code();
    let session = hs.into_transport()?;
    Ok((NoiseStream::new(stream, session), mode, sas))
}

/// Encrypted, frame-oriented TCP connection.
pub struct NoiseStream {
    stream: TcpStream,
    session: NoiseSession,
    send_seq: u32,
}

impl NoiseStream {
    pub fn new(stream: TcpStream, session: NoiseSession) -> Self {
        Self {
            stream,
            session,
            send_seq: 0,
        }
    }

    pub fn session(&self) -> &NoiseSession {
        &self.session
    }

    /// Split into an independent reader and writer so a peer session can keep reading while a
    /// large blob is being written (no head-of-line deadlock, no cancelled partial reads).
    pub fn into_split(self) -> (NoiseReader, NoiseWriter) {
        let (rd, wr) = self.stream.into_split();
        let session = Arc::new(Mutex::new(self.session));
        (
            NoiseReader {
                rd,
                session: Arc::clone(&session),
            },
            NoiseWriter {
                wr,
                session,
                send_seq: self.send_seq,
            },
        )
    }

    pub fn peer_addr(&self) -> std::io::Result<std::net::SocketAddr> {
        self.stream.peer_addr()
    }

    /// Encrypt and transmit a single frame, triggering a `REKEY` first if the policy requires it.
    pub async fn send_frame(&mut self, frame: &Frame) -> Result<(), EngineError> {
        if self.session.needs_rekey() && frame.header.msg_type != types::REKEY {
            let rekey_payload = Message::Rekey(Rekey).encode_payload()?;
            let seq = self.next_seq();
            let rekey_frame = Frame::new(types::REKEY, Flags::empty(), 0, seq, rekey_payload)?;
            let ct = self.session.encrypt(&rekey_frame.encode())?;
            write_noise_msg(&mut self.stream, &ct).await?;
            self.session.rekey_outgoing();
        }
        let ct = self.session.encrypt(&frame.encode())?;
        write_noise_msg(&mut self.stream, &ct).await?;
        Ok(())
    }

    /// Encode, optionally zstd-compress, split into frames, and send a logical [`Message`].
    pub async fn send_message(&mut self, stream_id: u32, msg: &Message) -> Result<(), EngineError> {
        let raw = msg.encode_payload()?;
        let mut flags = msg.default_flags();
        let wire_payload = if Message::is_blob_type(msg.msg_type()) {
            raw
        } else {
            let (buf, compressed) = maybe_compress_payload(&raw);
            if compressed {
                flags = flags | Flags::ZSTD;
            }
            buf
        };
        let frames = split_message(
            msg.msg_type(),
            flags,
            stream_id,
            &mut self.send_seq,
            &wire_payload,
        )?;
        for frame in &frames {
            self.send_frame(frame).await?;
        }
        Ok(())
    }

    /// Stream raw blob chunks (`CLIP_DATA` or `FILE_DATA`) on `stream_id`.
    pub async fn send_blob(
        &mut self,
        msg_type: u8,
        stream_id: u32,
        data: &[u8],
    ) -> Result<(), EngineError> {
        let mut chunker = BlobChunker::new(msg_type, stream_id, data);
        while let Some(frame) = chunker.next_frame(&mut self.send_seq) {
            self.send_frame(&frame).await?;
        }
        Ok(())
    }

    /// Read and decrypt the next frame. Handles incoming `REKEY` transparently.
    pub async fn recv_frame(&mut self) -> Result<Frame, EngineError> {
        loop {
            let ct = read_noise_msg(&mut self.stream).await?;
            let pt = self.session.decrypt(&ct)?;
            let frame = Frame::decode(&pt)?;
            if frame.header.msg_type == types::REKEY {
                self.session.rekey_incoming();
                continue;
            }
            return Ok(frame);
        }
    }

    /// Decompress a reassembled payload if `Flags::ZSTD` is set.
    pub fn maybe_decompress(flags: Flags, payload: Vec<u8>) -> Result<Vec<u8>, EngineError> {
        if flags.contains(Flags::ZSTD) {
            decompress_zstd(&payload, MAX_MESSAGE)
        } else {
            Ok(payload)
        }
    }

    fn next_seq(&mut self) -> u32 {
        let s = self.send_seq;
        self.send_seq = self.send_seq.wrapping_add(1);
        s
    }
}

fn lock_session(
    session: &Arc<Mutex<NoiseSession>>,
) -> Result<std::sync::MutexGuard<'_, NoiseSession>, EngineError> {
    session.lock().map_err(|_| EngineError::Closed)
}

/// Read half of a split [`NoiseStream`]. Owned by one dedicated reader task.
pub struct NoiseReader {
    rd: OwnedReadHalf,
    session: Arc<Mutex<NoiseSession>>,
}

impl NoiseReader {
    /// Read and decrypt the next frame. Handles incoming `REKEY` transparently.
    pub async fn recv_frame(&mut self) -> Result<Frame, EngineError> {
        loop {
            let ct = read_noise_msg(&mut self.rd).await?;
            let frame = {
                let mut s = lock_session(&self.session)?;
                let pt = s.decrypt(&ct)?;
                let frame = Frame::decode(&pt)?;
                if frame.header.msg_type == types::REKEY {
                    s.rekey_incoming();
                    None
                } else {
                    Some(frame)
                }
            };
            if let Some(f) = frame {
                return Ok(f);
            }
        }
    }
}

/// Write half of a split [`NoiseStream`].
pub struct NoiseWriter {
    wr: OwnedWriteHalf,
    session: Arc<Mutex<NoiseSession>>,
    send_seq: u32,
}

impl NoiseWriter {
    fn next_seq(&mut self) -> u32 {
        let s = self.send_seq;
        self.send_seq = self.send_seq.wrapping_add(1);
        s
    }

    /// Encrypt and transmit a single frame, triggering a `REKEY` first if the policy requires it.
    pub async fn send_frame(&mut self, frame: &Frame) -> Result<(), EngineError> {
        let needs_rekey =
            lock_session(&self.session)?.needs_rekey() && frame.header.msg_type != types::REKEY;
        if needs_rekey {
            let rekey_payload = Message::Rekey(Rekey).encode_payload()?;
            let seq = self.next_seq();
            let rekey_frame = Frame::new(types::REKEY, Flags::empty(), 0, seq, rekey_payload)?;
            let ct = {
                let mut s = lock_session(&self.session)?;
                let ct = s.encrypt(&rekey_frame.encode())?;
                s.rekey_outgoing();
                ct
            };
            write_noise_msg(&mut self.wr, &ct).await?;
        }
        let ct = lock_session(&self.session)?.encrypt(&frame.encode())?;
        write_noise_msg(&mut self.wr, &ct).await?;
        Ok(())
    }

    /// Encode, optionally zstd-compress, split into frames, and send a logical [`Message`].
    pub async fn send_message(&mut self, stream_id: u32, msg: &Message) -> Result<(), EngineError> {
        let raw = msg.encode_payload()?;
        let mut flags = msg.default_flags();
        let wire_payload = if Message::is_blob_type(msg.msg_type()) {
            raw
        } else {
            let (buf, compressed) = maybe_compress_payload(&raw);
            if compressed {
                flags = flags | Flags::ZSTD;
            }
            buf
        };
        let frames = split_message(
            msg.msg_type(),
            flags,
            stream_id,
            &mut self.send_seq,
            &wire_payload,
        )?;
        for frame in &frames {
            self.send_frame(frame).await?;
        }
        Ok(())
    }

    /// Stream raw blob chunks (`CLIP_DATA` or `FILE_DATA`) on `stream_id`.
    pub async fn send_blob(
        &mut self,
        msg_type: u8,
        stream_id: u32,
        data: &[u8],
    ) -> Result<(), EngineError> {
        let mut chunker = BlobChunker::new(msg_type, stream_id, data);
        while let Some(frame) = chunker.next_frame(&mut self.send_seq) {
            self.send_frame(&frame).await?;
        }
        Ok(())
    }

    /// Send one raw blob chunk (≤ `MAX_PAYLOAD` bytes) with explicit `MORE` / `FIN` / `CANCEL`
    /// flags, so a large file can be interleaved with higher-priority frames.
    pub async fn send_chunk(
        &mut self,
        msg_type: u8,
        stream_id: u32,
        flags: Flags,
        payload: Vec<u8>,
    ) -> Result<(), EngineError> {
        let seq = self.next_seq();
        let frame = Frame::new(msg_type, flags, stream_id, seq, payload)?;
        self.send_frame(&frame).await
    }
}

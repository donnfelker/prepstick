//! Streaming body decryption: one chunk in memory at a time.

use std::fs::File;
use std::io::{self, Read};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::XChaCha20Poly1305;
use sha2::{Digest, Sha256};

use crate::error::UpdateError;
use crate::format::{ContentKey, Header, Layout, NONCE_PREFIX_LEN, chunk_aad, chunk_nonce};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Reading,
    /// Every chunk opened and the body hash matched.
    Verified,
    Failed,
}

/// Decrypts an update body in order. Each chunk is checked as it is read: its index and
/// whether it is the last are bound into the nonce and associated data, so chunks cannot
/// be swapped, dropped or cut off. At the end the SHA-256 of the encrypted body must
/// equal the signed `body_sha256`.
pub struct BodyReader {
    file: File,
    cipher: XChaCha20Poly1305,
    prefix: [u8; NONCE_PREFIX_LEN],
    layout: Layout,
    expected_sha256: [u8; 32],
    next: u64,
    sealed: Vec<u8>,
    plain: Vec<u8>,
    pos: usize,
    hasher: Sha256,
    state: State,
}

impl BodyReader {
    pub(crate) fn new(file: File, header: &Header, key: &ContentKey) -> Result<Self, UpdateError> {
        let layout = Layout::from_header(header)?;
        let mut prefix = [0u8; NONCE_PREFIX_LEN];
        hex::decode_to_slice(&header.nonce_prefix, &mut prefix)
            .map_err(|_| UpdateError::damaged("nonce_prefix"))?;
        let mut expected_sha256 = [0u8; 32];
        hex::decode_to_slice(&header.body_sha256, &mut expected_sha256)
            .map_err(|_| UpdateError::damaged("body_sha256"))?;
        Ok(Self {
            file,
            cipher: XChaCha20Poly1305::new_from_slice(key.0.as_ref()).expect("32-byte key"),
            prefix,
            layout,
            expected_sha256,
            next: 0,
            sealed: Vec::with_capacity(layout.sealed_chunk as usize),
            plain: Vec::new(),
            pos: 0,
            hasher: Sha256::new(),
            state: State::Reading,
        })
    }

    /// True once every chunk has opened and the body hash matched.
    pub fn verified(&self) -> bool {
        self.state == State::Verified
    }

    /// Bytes the reader holds in memory for chunks (for tests: about two chunks).
    pub fn buffered_capacity(&self) -> usize {
        self.sealed.capacity() + self.plain.capacity()
    }

    /// Read the next chunk into `plain`. `Ok(false)` at the end, after the hash check.
    fn next_chunk(&mut self) -> Result<bool, UpdateError> {
        match self.state {
            State::Verified => return Ok(false),
            State::Failed => return Err(UpdateError::damaged("an earlier chunk failed")),
            State::Reading => {}
        }
        if self.next == self.layout.chunk_count {
            let got: [u8; 32] = std::mem::take(&mut self.hasher).finalize().into();
            if got != self.expected_sha256 {
                self.state = State::Failed;
                return Err(UpdateError::damaged(
                    "the body does not match its signed hash",
                ));
            }
            self.state = State::Verified;
            return Ok(false);
        }
        let index = self.next;
        let last = index + 1 == self.layout.chunk_count;
        let len = if last {
            self.layout.last_sealed
        } else {
            self.layout.sealed_chunk
        } as usize;
        self.sealed.resize(len, 0);
        if let Err(e) = self.file.read_exact(&mut self.sealed) {
            self.state = State::Failed;
            return Err(if e.kind() == io::ErrorKind::UnexpectedEof {
                UpdateError::damaged(format!("the file ends inside chunk {index}"))
            } else {
                UpdateError::Io(e)
            });
        }
        self.hasher.update(&self.sealed);
        let aad = chunk_aad(index, last);
        match self.cipher.decrypt(
            &chunk_nonce(&self.prefix, index),
            Payload {
                msg: &self.sealed,
                aad: &aad,
            },
        ) {
            Ok(p) => {
                self.plain = p;
                self.pos = 0;
                self.next += 1;
                Ok(true)
            }
            Err(_) => {
                self.state = State::Failed;
                Err(UpdateError::damaged(format!(
                    "chunk {index} failed its check"
                )))
            }
        }
    }

    /// Read whatever is left and check the body hash. Call this before committing
    /// anything read from the body.
    pub fn finish(mut self) -> Result<(), UpdateError> {
        while self.next_chunk()? {}
        Ok(())
    }
}

impl Read for BodyReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.pos == self.plain.len() {
            match self.next_chunk() {
                Ok(true) => {}
                Ok(false) => return Ok(0),
                Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e)),
            }
        }
        let n = buf.len().min(self.plain.len() - self.pos);
        buf[..n].copy_from_slice(&self.plain[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

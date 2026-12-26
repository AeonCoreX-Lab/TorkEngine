//! Streaming chunk API.
//!
//! The stream is a sequence of independent frames; each frame is one
//! self-describing blob from [`crate::compress`] prefixed with its total
//! length (`u32` LE). Frames are independent on purpose: a corrupt frame
//! is detected by its CRC and reported, and the decoder can resync at the
//! next frame boundary instead of losing the whole stream. The trade-off
//! is a slightly worse ratio than one giant zstd frame, bounded by the
//! chunk size (64 KiB by default).
//!
//! Both sides accept arbitrarily split input: feed bytes in, get whole
//! frames (compressor) or whole decompressed chunks (decoder) out.

use crate::codec::{compress, decompress, Options};
use crate::error::{CompressError, Result};

/// Default uncompressed bytes per frame.
pub const DEFAULT_CHUNK_SIZE: usize = 64 * 1024;

/// Incremental compressor. Buffering is bounded by `chunk_size`.
pub struct ChunkCompressor {
    options: Options,
    chunk_size: usize,
    buffer: Vec<u8>,
}

impl ChunkCompressor {
    pub fn new(options: Options) -> ChunkCompressor {
        Self::with_chunk_size(options, DEFAULT_CHUNK_SIZE)
    }

    pub fn with_chunk_size(options: Options, chunk_size: usize) -> ChunkCompressor {
        ChunkCompressor {
            options,
            chunk_size: chunk_size.max(1),
            buffer: Vec::new(),
        }
    }

    /// Feed input; returns framed bytes for every chunk that filled up
    /// (possibly empty). Concatenate all outputs plus [`Self::finish`].
    pub fn push(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut rest = input;
        while !rest.is_empty() {
            let room = self.chunk_size - self.buffer.len();
            let take = room.min(rest.len());
            self.buffer.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.buffer.len() == self.chunk_size {
                self.flush_frame(&mut out)?;
            }
        }
        Ok(out)
    }

    /// Flush the final partial chunk (if any) and finish the stream.
    pub fn finish(mut self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        if !self.buffer.is_empty() {
            self.flush_frame(&mut out)?;
        }
        Ok(out)
    }

    fn flush_frame(&mut self, out: &mut Vec<u8>) -> Result<()> {
        let blob = compress(&self.buffer, self.options)?;
        out.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        out.extend_from_slice(&blob);
        self.buffer.clear();
        Ok(())
    }
}

/// Incremental decoder matching [`ChunkCompressor`].
pub struct ChunkDecompressor {
    buffer: Vec<u8>,
}

impl Default for ChunkDecompressor {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkDecompressor {
    pub fn new() -> ChunkDecompressor {
        ChunkDecompressor { buffer: Vec::new() }
    }

    /// Feed framed bytes (any split); returns decompressed bytes for every
    /// frame that completed. A corrupt frame returns an error and its
    /// bytes are consumed, so the caller may keep feeding later frames.
    pub fn push(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        self.buffer.extend_from_slice(input);
        let mut out = Vec::new();
        loop {
            if self.buffer.len() < 4 {
                break;
            }
            let frame_len =
                u32::from_le_bytes(self.buffer[0..4].try_into().unwrap()) as usize;
            if self.buffer.len() < 4 + frame_len {
                break;
            }
            let frame: Vec<u8> = self.buffer.drain(..4 + frame_len).collect();
            // On error the frame is already consumed: stream can resync.
            out.extend_from_slice(&decompress(&frame[4..])?);
        }
        Ok(out)
    }

    /// Call at end of stream; errors if a partial frame is still buffered.
    pub fn finish(self) -> Result<()> {
        if self.buffer.is_empty() {
            Ok(())
        } else {
            Err(CompressError::Truncated)
        }
    }
}

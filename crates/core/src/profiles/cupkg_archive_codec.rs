//! Bounded single-member Gzip and a seekable scratch file for its inner ZIP.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, Write};

use aes_gcm::aead::{OsRng, rand_core::RngCore};
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};

use super::{MAX_ARCHIVE, at, invalid};

#[cfg(unix)]
#[path = "cupkg_archive_scratch_unix.rs"]
mod scratch;
#[cfg(windows)]
#[path = "cupkg_archive_scratch_windows.rs"]
mod scratch;

// RFC 1952 §2.3.1: fixed Gzip identification bytes.
pub(super) const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

pub(super) fn scratch_file() -> io::Result<File> {
    #[cfg(any(unix, windows))]
    {
        let mut nonce = [0; 16];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|error| io::Error::other(error.to_string()))?;
        let name = format!("cuprum-cupkg-{:032x}.tmp", u128::from_ne_bytes(nonce));
        let path = std::env::temp_dir().join(name);
        scratch::open(&path).map_err(|error| at(&path, error))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub(super) fn encode(mut input: impl Read, output: impl Write) -> io::Result<()> {
    let mut gzip = GzEncoder::new(output, Compression::default());
    io::copy(&mut input, &mut gzip)?;
    gzip.finish()?;
    Ok(())
}

pub(super) fn decode(input: impl Read) -> io::Result<(File, u64)> {
    let mut file = scratch_file()?;
    let len = decode_member(input, &mut file, MAX_ARCHIVE)?;
    file.rewind()?;
    Ok((file, len))
}

fn decode_member(input: impl Read, mut output: impl Write, limit: u64) -> io::Result<u64> {
    let mut decoder = GzDecoder::new(BufReader::new(input.take(MAX_ARCHIVE + 1)));
    let len = io::copy(&mut (&mut decoder).take(limit), &mut output)?;
    // Probe past the exact limit without writing another byte. The EOF read
    // also forces trailer CRC and size verification when len equals limit.
    if len == limit && decoder.read(&mut [0])? != 0 {
        return Err(invalid("expanded ZIP exceeds size limit"));
    }
    let mut input = decoder.into_inner();
    if !input.fill_buf()?.is_empty() {
        return Err(invalid("trailing bytes after Gzip member"));
    }
    if input.get_ref().limit() == 0 {
        return Err(invalid("container exceeds size limit"));
    }
    Ok(len)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "in-memory Gzip fixtures")]
mod tests {
    use super::*;

    #[test]
    fn enforces_expanded_limit_and_validates_trailer_at_the_boundary() {
        let mut member = Vec::new();
        encode(&b"abcd"[..], &mut member).unwrap();
        let mut output = Vec::new();
        assert_eq!(decode_member(member.as_slice(), &mut output, 4).unwrap(), 4);
        assert_eq!(output, b"abcd");

        output.clear();
        let error = decode_member(member.as_slice(), &mut output, 3).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("expanded ZIP exceeds size limit")
        );
        assert_eq!(output, b"abc");

        member.pop();
        assert!(decode_member(member.as_slice(), io::sink(), 4).is_err());
    }

    #[test]
    fn rejects_corruption_trailing_bytes_and_a_second_member() {
        let mut member = Vec::new();
        encode(&b"abcd"[..], &mut member).unwrap();
        let mut corrupted = member.clone();
        let crc_offset = corrupted.len() - 8;
        corrupted[crc_offset] ^= 1;
        assert!(decode_member(corrupted.as_slice(), io::sink(), 10).is_err());

        for suffix in [&b"x"[..], member.as_slice()] {
            let mut invalid = member.clone();
            invalid.extend_from_slice(suffix);
            let error = decode_member(invalid.as_slice(), io::sink(), 10).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("trailing bytes after Gzip member")
            );
        }
    }
}

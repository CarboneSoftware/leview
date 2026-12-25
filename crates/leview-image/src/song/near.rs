//! A file that is read with many small jumps, as the tags are. [`BufReader`] forgets what it has read with each jump,
//! also with those that end inside it: an AAC of an hour has more than a hundred thousand.

use std::io::{self, BufReader, Read, Seek, SeekFrom};

pub struct Near<R> {
    file: BufReader<R>,
    position: u64,
}

impl<R: Read + Seek> Near<R> {
    /// From the point where the file is.
    pub fn new(mut file: R) -> io::Result<Self> {
        Ok(Self {
            position: file.stream_position()?,
            file: BufReader::new(file),
        })
    }
}

impl<R: Read> Read for Near<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let length = self.file.read(bytes)?;
        self.position += length as u64;
        Ok(length)
    }
}

impl<R: Read + Seek> Seek for Near<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::Start(to) => Some(to),
            SeekFrom::Current(by) => self.position.checked_add_signed(by),
            // Only the file knows it.
            SeekFrom::End(_) => {
                self.position = self.file.seek(to)?;
                return Ok(self.position);
            }
        };
        let to = to.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        match to.checked_signed_diff(self.position) {
            Some(by) => self.file.seek_relative(by)?,
            None => {
                self.file.seek(SeekFrom::Start(to))?;
            }
        }
        self.position = to;
        Ok(to)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io::Cursor;

    use super::*;

    /// Counts how many times it is used.
    struct Counted<'a>(Cursor<Vec<u8>>, &'a Cell<usize>);

    impl Read for Counted<'_> {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            self.1.set(self.1.get() + 1);
            self.0.read(bytes)
        }
    }

    impl Seek for Counted<'_> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.1.set(self.1.get() + 1);
            self.0.seek(to)
        }
    }

    #[test]
    fn it_gives_the_same_as_the_file() {
        let bytes: Vec<_> = (0..100_000_u32).flat_map(u32::to_le_bytes).collect();
        let mut plain = Cursor::new(bytes.clone());
        plain.set_position(10);
        let mut near = Near::new(plain.clone()).unwrap();
        let mut number = 7_u64;
        for step in 0..5_000 {
            number = number.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
            let far = (number >> 33) % 410_000;
            let to = match step % 4 {
                0 => SeekFrom::Start(far),
                1 => SeekFrom::End(-(far as i64)),
                _ => SeekFrom::Current((far % 3_000) as i64 - 1_500),
            };
            assert_eq!(near.seek(to).ok(), plain.seek(to).ok(), "{to:?}");
            let mut read = [[0; 9]; 2];
            let lengths = [
                near.read_exact(&mut read[0]).is_ok(),
                plain.read_exact(&mut read[1]).is_ok(),
            ];
            assert_eq!(lengths[0], lengths[1]);
            if lengths[0] {
                assert_eq!(read[0], read[1]);
            } else {
                near.seek(SeekFrom::Start(0)).unwrap();
                plain.seek(SeekFrom::Start(0)).unwrap();
            }
        }
        assert!(near.seek(SeekFrom::Start(0)).is_ok());
        assert!(near.seek(SeekFrom::Current(-1)).is_err());
        assert_eq!(near.stream_position().unwrap(), 0, "it stays where it was");
    }

    #[test]
    fn small_jumps_do_not_read_the_file_again() {
        let uses = Cell::new(0);
        let file = Counted(Cursor::new(vec![0; 1 << 20]), &uses);
        let mut near = Near::new(file).unwrap();
        // As lofty goes through the frames of an AAC: the header of one, that of the next one, and back.
        for frame in 0..4_000_u64 {
            near.seek(SeekFrom::Start(frame * 256)).unwrap();
            near.read_exact(&mut [0; 7]).unwrap();
            near.seek(SeekFrom::Current(249)).unwrap();
            near.read_exact(&mut [0; 4]).unwrap();
        }
        // It holds 8 KiB, so it needs 128 reads for the whole megabyte.
        assert!(uses.get() < 1_000, "{} uses of the file", uses.get());
    }
}

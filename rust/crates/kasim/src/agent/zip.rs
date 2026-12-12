//! `Fakezip` (core/api/fakezip.ml: uncompressed ZIP archives in memory),
//! `Crc32.string` (core/dataStructures/crc32.ml) and `Base64.encode`
//! (core/dataStructures/base64.ml).

/// `Crc32.string ~crc:0l data 0 (String.length data)` (the CRC-32 of zlib)
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, t) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut acc = 0xffff_ffffu32;
    for &b in data {
        acc = table[((acc ^ u32::from(b)) & 0xff) as usize] ^ (acc >> 8);
    }
    acc ^ 0xffff_ffff
}

/// `Base64.encode ~pad:true` with the default alphabet
pub fn base64(input: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).map_or(0, |&x| u32::from(x));
        let b2 = chunk.get(2).map_or(0, |&x| u32::from(x));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(A[((n >> 18) & 63) as usize] as char);
        out.push(A[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { A[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { A[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// `Fakezip.dostime_of_unixtime` (`Unix.localtime`)
fn dostime(t: i64) -> (u32, u32) {
    // SAFETY: localtime_r only writes into the struct we pass
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let tt: libc::time_t = t as libc::time_t;
        libc::localtime_r(&tt, &mut tm);
        tm
    };
    let time = ((tm.tm_sec as u32) >> 1) + ((tm.tm_min as u32) << 5) + ((tm.tm_hour as u32) << 11);
    let date = (tm.tm_mday as u32) + (((tm.tm_mon + 1) as u32) << 5) + (((tm.tm_year - 80) as u32) << 9);
    (time, date)
}

/// `Unix.time ()` (seconds; `localtime` truncates)
fn unix_time() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

struct Entry {
    filename: Vec<u8>,
    mtime: i64,
    crc: u32,
    size: usize,
    offset: usize,
}

/// `Fakezip.out_file` (no comment, no extra data)
#[derive(Default)]
pub struct ZipOut {
    buf: Vec<u8>,
    entries: Vec<Entry>,
}

/// `Fakezip.Error (zip, file, msg)`: the message `"Zip error in " ^ file ^
/// ": " ^ msg` of `simulation_outputs_zip`
pub type ZipError = String;

impl ZipOut {
    fn w2(&mut self, n: u32) {
        self.buf.push((n & 0xff) as u8);
        self.buf.push(((n >> 8) & 0xff) as u8);
    }

    fn w4(&mut self, n: u32) {
        self.w2(n & 0xffff);
        self.w2(n >> 16);
    }

    /// `Fakezip.add_entry data ofile name`
    pub fn add_entry(&mut self, data: &[u8], name: &[u8]) -> Result<(), ZipError> {
        if name.len() >= 0x10000 {
            return Err(format!("Zip error in {}: filename too long", ocaml_compat::ostr::of_bytes(name)));
        }
        let mtime = unix_time();
        let pos = self.buf.len();
        self.w4(0x0403_4b50);
        self.w2(10);
        self.w2(8);
        self.w2(0);
        let (time, date) = dostime(mtime);
        self.w2(time);
        self.w2(date);
        self.w4(0);
        self.w4(0);
        self.w4(0);
        self.w2(name.len() as u32);
        self.w2(0);
        self.buf.extend_from_slice(name);
        let crc = crc32(data);
        self.buf.extend_from_slice(data);
        self.w4(0x0807_4b50);
        self.w4(crc);
        self.w4(data.len() as u32);
        self.w4(data.len() as u32);
        self.entries.push(Entry { filename: name.to_vec(), mtime, crc, size: data.len(), offset: pos });
        Ok(())
    }

    /// `Fakezip.close_out`
    pub fn close_out(mut self) -> Result<Vec<u8>, ZipError> {
        let start_cd = self.buf.len();
        let entries = std::mem::take(&mut self.entries);
        for e in &entries {
            self.w4(0x0201_4b50);
            self.w2(10);
            self.w2(10);
            self.w2(8);
            self.w2(0);
            let (time, date) = dostime(e.mtime);
            self.w2(time);
            self.w2(date);
            self.w4(e.crc);
            self.w4(e.size as u32);
            self.w4(e.size as u32);
            self.w2(e.filename.len() as u32);
            self.w2(0);
            self.w2(0);
            self.w2(0);
            self.w2(0);
            self.w4(0);
            self.w4(e.offset as u32);
            self.buf.extend_from_slice(&e.filename);
        }
        let cd_size = self.buf.len() - start_cd;
        let n = entries.len();
        if n >= 0x10000 {
            return Err("Zip error in : too many entries".to_string());
        }
        self.w4(0x0605_4b50);
        self.w2(0);
        self.w2(0);
        self.w2(n as u32);
        self.w2(n as u32);
        self.w4(cd_size as u32);
        self.w4(start_cd as u32);
        self.w2(0);
        Ok(self.buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
    }
}

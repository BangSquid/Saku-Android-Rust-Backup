use std::path::Path;
use std::sync::atomic::{Ordering, compiler_fence};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PBKDF2_ITERATIONS: u32 = 100_000;
pub const PBKDF2_LEGACY_V3_ITERATIONS: u32 = 60_000;

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// Overwrites sensitive byte slices with zeroes using volatile writes so the
/// compiler cannot optimize away scrubbing of cryptographic keys or PINs.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` points to a valid initialized mutable `u8`.
        unsafe { core::ptr::write_volatile(b, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

pub fn zeroize_u32_words(words: &mut [u32]) {
    for w in words.iter_mut() {
        // SAFETY: `w` points to a valid initialized mutable `u32`.
        unsafe { core::ptr::write_volatile(w, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Scrubs a `String`'s backing buffer before truncating it to empty.
pub fn zeroize_string(s: &mut String) {
    // SAFETY: writing ASCII zeroes preserves valid UTF-8 before clearing.
    let bytes = unsafe { s.as_bytes_mut() };
    zeroize_bytes(bytes);
    s.clear();
}

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0_u32; 64];
    for (i, chunk) in block.chunks_exact(4).enumerate() {
        w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
    zeroize_u32_words(&mut w);
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut state = H0;
    let mut full = data.chunks_exact(64);
    for block in &mut full {
        let arr: &[u8; 64] = block.try_into().expect("64-byte block");
        sha256_compress(&mut state, arr);
    }

    let rem = full.remainder();
    let mut tail = [0_u8; 128];
    tail[..rem.len()].copy_from_slice(rem);
    tail[rem.len()] = 0x80;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let total_blocks = if rem.len() < 56 { 1 } else { 2 };
    let len_offset = total_blocks * 64 - 8;
    tail[len_offset..len_offset + 8].copy_from_slice(&bit_len.to_be_bytes());

    for b in 0..total_blocks {
        let arr: &[u8; 64] = tail[b * 64..(b + 1) * 64]
            .try_into()
            .expect("64-byte tail block");
        sha256_compress(&mut state, arr);
    }
    zeroize_bytes(&mut tail);

    let mut out = [0_u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    zeroize_u32_words(&mut state);
    out
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut key_block = [0_u8; 64];
    if key.len() > 64 {
        let mut hashed = sha256(key);
        key_block[..32].copy_from_slice(&hashed);
        zeroize_bytes(&mut hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut inner = Vec::with_capacity(64 + data.len());
    for &b in &key_block {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(data);
    let mut inner_hash = sha256(&inner);
    zeroize_bytes(&mut inner);

    let mut outer = [0_u8; 96];
    for (i, &b) in key_block.iter().enumerate() {
        outer[i] = b ^ 0x5c;
    }
    outer[64..96].copy_from_slice(&inner_hash);
    let out = sha256(&outer);
    zeroize_bytes(&mut key_block);
    zeroize_bytes(&mut inner_hash);
    zeroize_bytes(&mut outer);
    out
}

pub fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let iters = iterations.max(1);
    let mut msg = Vec::with_capacity(salt.len() + 4);
    msg.extend_from_slice(salt);
    msg.extend_from_slice(&1_u32.to_be_bytes());

    let mut u = hmac_sha256(password, &msg);
    zeroize_bytes(&mut msg);
    let mut dk = u;
    for _ in 1..iters {
        u = hmac_sha256(password, &u);
        for (dst, &src) in dk.iter_mut().zip(u.iter()) {
            *dst ^= src;
        }
    }
    zeroize_bytes(&mut u);
    dk
}

#[inline]
fn quarter_round(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    state[a] = state[a].wrapping_add(state[b]);
    state[d] ^= state[a];
    state[d] = state[d].rotate_left(16);

    state[c] = state[c].wrapping_add(state[d]);
    state[b] ^= state[c];
    state[b] = state[b].rotate_left(12);

    state[a] = state[a].wrapping_add(state[b]);
    state[d] ^= state[a];
    state[d] = state[d].rotate_left(8);

    state[c] = state[c].wrapping_add(state[d]);
    state[b] ^= state[c];
    state[b] = state[b].rotate_left(7);
}

/// RFC 8439 Section 2.3 ChaCha20 block function (64-byte keystream block).
pub fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut initial = [0_u32; 16];
    initial[0] = 0x6170_7865;
    initial[1] = 0x3320_646e;
    initial[2] = 0x7962_2d32;
    initial[3] = 0x6b20_6574;
    for i in 0..8 {
        let o = i * 4;
        initial[4 + i] = u32::from_le_bytes([key[o], key[o + 1], key[o + 2], key[o + 3]]);
    }
    initial[12] = counter;
    initial[13] = u32::from_le_bytes([nonce[0], nonce[1], nonce[2], nonce[3]]);
    initial[14] = u32::from_le_bytes([nonce[4], nonce[5], nonce[6], nonce[7]]);
    initial[15] = u32::from_le_bytes([nonce[8], nonce[9], nonce[10], nonce[11]]);

    let mut working = initial;
    for _ in 0..10 {
        quarter_round(&mut working, 0, 4, 8, 12);
        quarter_round(&mut working, 1, 5, 9, 13);
        quarter_round(&mut working, 2, 6, 10, 14);
        quarter_round(&mut working, 3, 7, 11, 15);
        quarter_round(&mut working, 0, 5, 10, 15);
        quarter_round(&mut working, 1, 6, 11, 12);
        quarter_round(&mut working, 2, 7, 8, 13);
        quarter_round(&mut working, 3, 4, 9, 14);
    }

    let mut out = [0_u8; 64];
    for i in 0..16 {
        let word = working[i].wrapping_add(initial[i]);
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_le_bytes());
    }
    zeroize_u32_words(&mut initial);
    zeroize_u32_words(&mut working);
    out
}

pub fn chacha20_xor(
    key: &[u8; 32],
    initial_counter: u32,
    nonce: &[u8; 12],
    input: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut counter = initial_counter;
    for chunk in input.chunks(64) {
        let mut ks = chacha20_block(key, counter, nonce);
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ ks[i]);
        }
        zeroize_bytes(&mut ks);
        counter = counter.wrapping_add(1);
    }
    out
}

/// RFC 8439 Section 2.5 Poly1305 one-time MAC in constant-time 26-bit limbs.
pub fn poly1305_mac(key: &[u8; 32], msg: &[u8]) -> [u8; 16] {
    let mut r_bytes = [0_u8; 16];
    r_bytes.copy_from_slice(&key[0..16]);
    r_bytes[3] &= 15;
    r_bytes[7] &= 15;
    r_bytes[11] &= 15;
    r_bytes[15] &= 15;
    r_bytes[4] &= 252;
    r_bytes[8] &= 252;
    r_bytes[12] &= 252;

    let r_u128 = u128::from_le_bytes(r_bytes);
    let r0 = r_u128 & 0x03ff_ffff;
    let r1 = (r_u128 >> 26) & 0x03ff_ffff;
    let r2 = (r_u128 >> 52) & 0x03ff_ffff;
    let r3 = (r_u128 >> 78) & 0x03ff_ffff;
    let r4 = (r_u128 >> 104) & 0x03ff_ffff;

    let s1 = r1 * 5;
    let s2 = r2 * 5;
    let s3 = r3 * 5;
    let s4 = r4 * 5;

    let mut h0: u128 = 0;
    let mut h1: u128 = 0;
    let mut h2: u128 = 0;
    let mut h3: u128 = 0;
    let mut h4: u128 = 0;

    for chunk in msg.chunks(16) {
        let mut padded = [0_u8; 17];
        padded[..chunk.len()].copy_from_slice(chunk);
        padded[chunk.len()] = 1;

        let lo = u128::from_le_bytes(padded[..16].try_into().expect("16 bytes"));
        let hi = padded[16] as u128;

        h0 += lo & 0x03ff_ffff;
        h1 += (lo >> 26) & 0x03ff_ffff;
        h2 += (lo >> 52) & 0x03ff_ffff;
        h3 += (lo >> 78) & 0x03ff_ffff;
        h4 += ((lo >> 104) & 0x03ff_ffff) | (hi << 24);

        let d0 = h0 * r0 + h1 * s4 + h2 * s3 + h3 * s2 + h4 * s1;
        let mut d1 = h0 * r1 + h1 * r0 + h2 * s4 + h3 * s3 + h4 * s2;
        let mut d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s4 + h4 * s3;
        let mut d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s4;
        let mut d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0;

        let mut c = d0 >> 26;
        h0 = d0 & 0x03ff_ffff;
        d1 += c;
        c = d1 >> 26;
        h1 = d1 & 0x03ff_ffff;
        d2 += c;
        c = d2 >> 26;
        h2 = d2 & 0x03ff_ffff;
        d3 += c;
        c = d3 >> 26;
        h3 = d3 & 0x03ff_ffff;
        d4 += c;
        c = d4 >> 26;
        h4 = d4 & 0x03ff_ffff;
        h0 += c * 5;
        c = h0 >> 26;
        h0 &= 0x03ff_ffff;
        h1 += c;
    }

    // Final carry propagation and constant-time reduction mod (2^130 - 5).
    let mut c = h1 >> 26;
    h1 &= 0x03ff_ffff;
    h2 += c;
    c = h2 >> 26;
    h2 &= 0x03ff_ffff;
    h3 += c;
    c = h3 >> 26;
    h3 &= 0x03ff_ffff;
    h4 += c;
    c = h4 >> 26;
    h4 &= 0x03ff_ffff;
    h0 += c * 5;
    c = h0 >> 26;
    h0 &= 0x03ff_ffff;
    h1 += c;

    let mut g0 = h0 + 5;
    c = g0 >> 26;
    g0 &= 0x03ff_ffff;
    let mut g1 = h1 + c;
    c = g1 >> 26;
    g1 &= 0x03ff_ffff;
    let mut g2 = h2 + c;
    c = g2 >> 26;
    g2 &= 0x03ff_ffff;
    let mut g3 = h3 + c;
    c = g3 >> 26;
    g3 &= 0x03ff_ffff;
    let g4 = (h4 + c).wrapping_sub(1_u128 << 26);

    // If g4 borrowed (top bit 1), h + 5 < 2^130 -> mask = 0 (keep h). Else mask = all-1s (take g).
    let mask = (g4 >> 127).wrapping_sub(1);
    h0 = (h0 & !mask) | (g0 & mask);
    h1 = (h1 & !mask) | (g1 & mask);
    h2 = (h2 & !mask) | (g2 & mask);
    h3 = (h3 & !mask) | (g3 & mask);
    h4 = (h4 & !mask) | (g4 & mask);

    let f = h0 | (h1 << 26) | (h2 << 52) | (h3 << 78) | (h4 << 104);
    let s = u128::from_le_bytes(key[16..32].try_into().expect("16 bytes"));
    let tag = f.wrapping_add(s).to_le_bytes();
    zeroize_bytes(&mut r_bytes);
    tag
}

fn poly1305_aead_tag(otk: &[u8; 32], aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
    let aad_pad = (16 - (aad.len() % 16)) % 16;
    let ct_pad = (16 - (ciphertext.len() % 16)) % 16;
    let mut mac_input = Vec::with_capacity(aad.len() + aad_pad + ciphertext.len() + ct_pad + 16);
    mac_input.extend_from_slice(aad);
    mac_input.resize(mac_input.len() + aad_pad, 0);
    mac_input.extend_from_slice(ciphertext);
    mac_input.resize(mac_input.len() + ct_pad, 0);
    mac_input.extend_from_slice(&(aad.len() as u64).to_le_bytes());
    mac_input.extend_from_slice(&(ciphertext.len() as u64).to_le_bytes());
    let tag = poly1305_mac(otk, &mac_input);
    zeroize_bytes(&mut mac_input);
    tag
}

/// RFC 8439 ChaCha20-Poly1305 AEAD encryption.
pub fn chacha20_poly1305_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let mut block0 = chacha20_block(key, 0, nonce);
    let mut otk = [0_u8; 32];
    otk.copy_from_slice(&block0[..32]);
    zeroize_bytes(&mut block0);

    let ciphertext = chacha20_xor(key, 1, nonce, plaintext);
    let tag = poly1305_aead_tag(&otk, aad, &ciphertext);
    zeroize_bytes(&mut otk);
    (ciphertext, tag)
}

/// RFC 8439 ChaCha20-Poly1305 AEAD authenticated decryption.
pub fn chacha20_poly1305_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &[u8],
    tag: &[u8; 16],
) -> Result<Vec<u8>, &'static str> {
    let mut block0 = chacha20_block(key, 0, nonce);
    let mut otk = [0_u8; 32];
    otk.copy_from_slice(&block0[..32]);
    zeroize_bytes(&mut block0);

    let expected_tag = poly1305_aead_tag(&otk, aad, ciphertext);
    zeroize_bytes(&mut otk);
    if !ct_eq(&expected_tag, tag) {
        return Err("Verifikasi integritas brankas gagal (kunci salah atau data diubah).");
    }
    Ok(chacha20_xor(key, 1, nonce, ciphertext))
}

/// Derives two domain-separated 256-bit keys from a PIN + salt via PBKDF2-HMAC-SHA256:
/// `(vault_encryption_key, stored_pin_verifier)`.
pub fn derive_vault_keys(pin: &str, salt: &[u8], iterations: u32) -> ([u8; 32], [u8; 32]) {
    let mut master = pbkdf2_hmac_sha256(pin.trim().as_bytes(), salt, iterations);
    let vault_key = hmac_sha256(&master, b"saku-vault-aead-v1");
    let verify_hash = hmac_sha256(&master, b"saku-pin-verify-v1");
    zeroize_bytes(&mut master);
    (vault_key, verify_hash)
}

/// Constant-time byte comparison to prevent timing side-channels.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(unix)]
fn os_random_bytes(out: &mut [u8]) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open("/dev/urandom") else {
        return false;
    };
    file.read_exact(out).is_ok()
}

#[cfg(windows)]
fn os_random_bytes(out: &mut [u8]) -> bool {
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            h_algorithm: *mut core::ffi::c_void,
            pb_buffer: *mut u8,
            cb_buffer: u32,
            dw_flags: u32,
        ) -> i32;
    }
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
    // SAFETY: `out` is a valid mutable byte slice and null algorithm handle is valid with BCRYPT_USE_SYSTEM_PREFERRED_RNG.
    let status = unsafe {
        BCryptGenRandom(
            core::ptr::null_mut(),
            out.as_mut_ptr(),
            out.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    status == 0
}

#[cfg(not(any(unix, windows)))]
fn os_random_bytes(_out: &mut [u8]) -> bool {
    false
}

pub fn generate_random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0_u8; N];
    if os_random_bytes(&mut buf) {
        return buf;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    let stack_addr = (&buf as *const _ as usize) as u128;
    let mut seed = [0_u8; 32];
    seed[..16].copy_from_slice(&nanos.to_le_bytes());
    seed[16..].copy_from_slice(&(pid ^ stack_addr.rotate_left(17)).to_le_bytes());
    let digest = sha256(&seed);
    let n = N.min(32);
    buf[..n].copy_from_slice(&digest[..n]);
    buf
}

pub fn generate_salt() -> [u8; 16] {
    generate_random_bytes::<16>()
}

pub fn generate_nonce() -> [u8; 12] {
    generate_random_bytes::<12>()
}

pub fn validate_pin_format(pin: &str) -> Result<(), &'static str> {
    let trimmed = pin.trim();
    let len = trimmed.len();
    if !(4..=6).contains(&len) {
        return Err("PIN harus terdiri dari 4 sampai 6 digit angka.");
    }
    if !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err("PIN hanya boleh berisi angka 0–9.");
    }
    let bytes = trimmed.as_bytes();
    if bytes.iter().all(|&b| b == bytes[0]) {
        return Err("Jangan gunakan angka yang sama semua (contoh: 0000 atau 1111).");
    }
    let ascending = bytes.windows(2).all(|w| w[1] == w[0] + 1);
    let descending = bytes.windows(2).all(|w| w[0] == w[1] + 1);
    if ascending || descending {
        return Err("Jangan gunakan urutan angka berurutan (contoh: 1234 atau 654321).");
    }
    Ok(())
}

pub fn hash_pin(pin: &str) -> (String, String) {
    let salt = generate_salt();
    let (mut vk, verify_hash) = derive_vault_keys(pin, &salt, PBKDF2_ITERATIONS);
    zeroize_bytes(&mut vk);
    (hex_encode(&salt), hex_encode(&verify_hash))
}

pub fn verify_pin_with_iterations(
    pin: &str,
    salt_hex: &str,
    hash_hex: &str,
    iterations: u32,
) -> Option<[u8; 32]> {
    let salt = hex_decode(salt_hex)?;
    let expected = hex_decode(hash_hex)?;
    if salt.is_empty() || expected.len() != 32 {
        return None;
    }
    let (mut vk, verify_hash) = derive_vault_keys(pin, &salt, iterations);
    if ct_eq(&verify_hash, &expected) {
        Some(vk)
    } else {
        zeroize_bytes(&mut vk);
        None
    }
}

pub fn verify_pin(pin: &str, salt_hex: &str, hash_hex: &str) -> bool {
    if let Some(mut vk) = verify_pin_with_iterations(pin, salt_hex, hash_hex, PBKDF2_ITERATIONS) {
        zeroize_bytes(&mut vk);
        true
    } else {
        false
    }
}

/// Verifies legacy v0.3.0 direct-PBKDF2 (60k) PIN hashes for seamless migration.
pub fn verify_legacy_v3_pin(pin: &str, salt_hex: &str, hash_hex: &str) -> bool {
    let Some(salt) = hex_decode(salt_hex) else {
        return false;
    };
    let Some(expected) = hex_decode(hash_hex) else {
        return false;
    };
    if salt.is_empty() || expected.len() != 32 {
        return false;
    }
    let mut dk = pbkdf2_hmac_sha256(pin.trim().as_bytes(), &salt, PBKDF2_LEGACY_V3_ITERATIONS);
    let ok = ct_eq(&dk, &expected);
    zeroize_bytes(&mut dk);
    ok
}

pub fn lockout_duration_secs(failed_attempts: u32) -> u64 {
    match failed_attempts {
        0..=4 => 0,
        5..=7 => 30,
        8..=9 => 120,
        _ => 300,
    }
}

pub fn sanitize_text(raw: &str, max_chars: usize) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect()
}

pub fn is_safe_backup_filename(name: &str) -> bool {
    if name.is_empty() || name.len() > 80 {
        return false;
    }
    if name.contains("..") || name.contains('/') || name.contains('\\') {
        return false;
    }
    if !name.ends_with(".json") || name == ".json" {
        return false;
    }
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Escapes CSV cells per RFC 4180 and neutralizes spreadsheet formula injection.
pub fn escape_csv_cell(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect();
    let neutralized = if clean.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{clean}")
    } else {
        clean
    };
    let escaped = neutralized.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

pub fn set_owner_only_permissions(path: &Path, is_dir: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if is_dir { 0o700 } else { 0o600 };
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        let _ = (path, is_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            hex_encode(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex_encode(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn hmac_sha256_matches_rfc4231() {
        let key = vec![0x0b_u8; 20];
        let mac = hmac_sha256(&key, b"Hi There");
        assert_eq!(
            hex_encode(&mac),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn pbkdf2_matches_rfc6070_vectors() {
        assert_eq!(
            hex_encode(&pbkdf2_hmac_sha256(b"password", b"salt", 1)),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );
        assert_eq!(
            hex_encode(&pbkdf2_hmac_sha256(b"password", b"salt", 2)),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );
    }

    #[test]
    fn chacha20_matches_rfc8439_vector() {
        let key: [u8; 32] =
            hex_decode("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
                .unwrap()
                .try_into()
                .unwrap();
        let nonce: [u8; 12] = hex_decode("000000000000004a00000000")
            .unwrap()
            .try_into()
            .unwrap();
        let plaintext = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let ct = chacha20_xor(&key, 1, &nonce, plaintext);
        assert_eq!(
            hex_encode(&ct),
            "6e2e359a2568f98041ba0728dd0d6981e97e7aec1d4360c20a27afccfd9fae0bf91b65c5524733ab8f593dabcd62b3571639d624e65152ab8f530c359f0861d807ca0dbf500d6a6156a38e088a22b65e52bc514d16ccf806818ce91ab77937365af90bbf74a35be6b40b8eedf2785e42874d"
        );
    }

    #[test]
    fn poly1305_matches_rfc8439_vector() {
        let key: [u8; 32] =
            hex_decode("85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b")
                .unwrap()
                .try_into()
                .unwrap();
        let msg = b"Cryptographic Forum Research Group";
        let tag = poly1305_mac(&key, msg);
        assert_eq!(hex_encode(&tag), "a8061dc1305136c6c22b8baf0c0127a9");
    }

    #[test]
    fn aead_matches_rfc8439_sunscreen_vector() {
        let key: [u8; 32] =
            hex_decode("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f")
                .unwrap()
                .try_into()
                .unwrap();
        let nonce: [u8; 12] = hex_decode("070000004041424344454647")
            .unwrap()
            .try_into()
            .unwrap();
        let aad: [u8; 12] = hex_decode("50515253c0c1c2c3c4c5c6c7")
            .unwrap()
            .try_into()
            .unwrap();
        let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

        let (ct, tag) = chacha20_poly1305_encrypt(&key, &nonce, &aad, pt);
        assert_eq!(
            hex_encode(&ct),
            "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d63dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b3692ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc3ff4def08e4b7a9de576d26586cec64b6116"
        );
        assert_eq!(hex_encode(&tag), "1ae10b594f09e26a7e902ecbd0600691");

        let decrypted = chacha20_poly1305_decrypt(&key, &nonce, &aad, &ct, &tag).unwrap();
        assert_eq!(decrypted, pt);
    }

    #[test]
    fn aead_rejects_tampered_ciphertext_tag_or_aad() {
        let key = generate_random_bytes::<32>();
        let nonce = generate_nonce();
        let aad = b"saku-vault-v1";
        let pt = b"{\"goals\":[{\"name\":\"Dana Darurat\",\"saved\":5000000}]}";

        let (mut ct, mut tag) = chacha20_poly1305_encrypt(&key, &nonce, aad, pt);

        // Tamper ciphertext
        ct[4] ^= 0x01;
        assert!(chacha20_poly1305_decrypt(&key, &nonce, aad, &ct, &tag).is_err());
        ct[4] ^= 0x01;

        // Tamper tag
        tag[0] ^= 0x80;
        assert!(chacha20_poly1305_decrypt(&key, &nonce, aad, &ct, &tag).is_err());
        tag[0] ^= 0x80;

        // Wrong AAD
        assert!(chacha20_poly1305_decrypt(&key, &nonce, b"wrong-aad", &ct, &tag).is_err());

        // Intact succeeds
        assert_eq!(
            chacha20_poly1305_decrypt(&key, &nonce, aad, &ct, &tag).unwrap(),
            pt
        );
    }

    #[test]
    fn validate_pin_rejects_weak_pins() {
        assert!(validate_pin_format("123").is_err());
        assert!(validate_pin_format("1234567").is_err());
        assert!(validate_pin_format("12ab").is_err());
        assert!(validate_pin_format("0000").is_err());
        assert!(validate_pin_format("999999").is_err());
        assert!(validate_pin_format("1234").is_err());
        assert!(validate_pin_format("4321").is_err());
        assert!(validate_pin_format("123456").is_err());
        assert!(validate_pin_format("654321").is_err());
        assert!(validate_pin_format("2580").is_ok());
        assert!(validate_pin_format("258049").is_ok());
    }

    #[test]
    fn pin_hashing_and_verification_work() {
        let (salt, hash) = hash_pin("258049");
        assert_eq!(salt.len(), 32);
        assert_eq!(hash.len(), 64);
        assert!(verify_pin("258049", &salt, &hash));
        assert!(!verify_pin("111111", &salt, &hash));
        assert!(!verify_pin("258049", "bad", &hash));
        assert!(ct_eq(b"secret", b"secret"));
        assert!(!ct_eq(b"secret", b"secrex"));
        assert!(!ct_eq(b"secret", b"sec"));
    }

    #[test]
    fn zeroize_clears_memory() {
        let mut buf = [0xAA_u8; 32];
        zeroize_bytes(&mut buf);
        assert!(buf.iter().all(|&b| b == 0));

        let mut secret = String::from("258049");
        zeroize_string(&mut secret);
        assert!(secret.is_empty());
    }

    #[test]
    fn lockout_escalates_cleanly() {
        assert_eq!(lockout_duration_secs(0), 0);
        assert_eq!(lockout_duration_secs(4), 0);
        assert_eq!(lockout_duration_secs(5), 30);
        assert_eq!(lockout_duration_secs(8), 120);
        assert_eq!(lockout_duration_secs(10), 300);
    }

    #[test]
    fn safe_filename_rejects_traversal() {
        assert!(is_safe_backup_filename("saku-backup-20261208-010203.json"));
        assert!(!is_safe_backup_filename("../secret.json"));
        assert!(!is_safe_backup_filename("sub/file.json"));
        assert!(!is_safe_backup_filename("sub\\file.json"));
        assert!(!is_safe_backup_filename(".json"));
        assert!(!is_safe_backup_filename("notes.txt"));
        assert!(!is_safe_backup_filename("bad name.json"));
    }

    #[test]
    fn csv_escaping_blocks_formula_injection() {
        assert_eq!(escape_csv_cell("=SUM(A1:A2)"), "\"'=SUM(A1:A2)\"");
        assert_eq!(
            escape_csv_cell("+cmd|' /C calc'!A0"),
            "\"'+cmd|' /C calc'!A0\""
        );
        assert_eq!(escape_csv_cell("-1+1"), "\"'-1+1\"");
        assert_eq!(escape_csv_cell("@HYPERLINK"), "\"'@HYPERLINK\"");
        assert_eq!(
            escape_csv_cell("Beli \"Buku\"\nBaru"),
            "\"Beli \"\"Buku\"\" Baru\""
        );
    }
}

use crate::canvas::{Canvas, Rgba};
use crate::state::receive_drop_dir;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct SharedFileEntry {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Clone)]
pub struct LanShareStatus {
    pub server_url: String,
    pub shared_files: Vec<SharedFileEntry>,
    pub active_transfer: Option<String>,
    pub progress: f32, // 0.0..=1.0
    pub last_received: Option<String>,
    pub event_seq: u64,
}

pub struct LanShareHandle {
    pub state: Arc<Mutex<LanShareStatus>>,
    pub qr_sprite: Canvas,
}

fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

impl LanShareHandle {
    pub fn start() -> Self {
        let listener = TcpListener::bind("0.0.0.0:0").ok();
        let port = listener
            .as_ref()
            .and_then(|l| l.local_addr().ok())
            .map(|a| a.port())
            .unwrap_or(0);
        let ip = detect_lan_ip();
        let url = if port > 0 {
            format!("http://{}:{}", ip, port)
        } else {
            "LAN unavailable".to_string()
        };

        let qr_sprite = render_qr_canvas(&url, 88);
        let state = Arc::new(Mutex::new(LanShareStatus {
            server_url: url,
            shared_files: Vec::new(),
            active_transfer: None,
            progress: 0.0,
            last_received: None,
            event_seq: 0,
        }));

        if let Some(listener) = listener {
            let st_clone = Arc::clone(&state);
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let st_req = Arc::clone(&st_clone);
                    std::thread::spawn(move || {
                        handle_http_client(stream, st_req);
                    });
                }
            });
        }

        Self { state, qr_sprite }
    }

    pub fn add_dropped_files(&self, paths: Vec<PathBuf>) {
        if let Ok(mut st) = self.state.lock() {
            for p in paths {
                if p.is_file() {
                    let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "file.bin".to_string());
                    st.shared_files.retain(|e| e.path != p);
                    st.shared_files.insert(0, SharedFileEntry { name, path: p, size });
                    if st.shared_files.len() > 8 {
                        st.shared_files.truncate(8);
                    }
                }
            }
            st.event_seq = st.event_seq.wrapping_add(1);
        }
    }
}

fn sanitize_filename(raw: &str) -> String {
    let decoded = percent_decode(raw);
    let base = decoded
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("upload.bin")
        .trim();
    let clean: String = base
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '.' | '-' | '_' | ' ' | '(' | ')') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() || clean == "." || clean == ".." {
        "received_file.bin".to_string()
    } else {
        clean
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn format_bytes(b: u64) -> String {
    if b >= 1_048_576 {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    } else if b >= 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{} B", b)
    }
}

fn handle_http_client(mut stream: TcpStream, state: Arc<Mutex<LanShareStatus>>) {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
    let mut hdr_buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 1024];
    let header_end;

    loop {
        let Ok(n) = stream.read(&mut tmp) else {
            return;
        };
        if n == 0 {
            return;
        }
        hdr_buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = hdr_buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if hdr_buf.len() > 32_768 {
            return;
        }
    }

    let hdr_str = String::from_utf8_lossy(&hdr_buf[..header_end]).into_owned();
    let mut lines = hdr_str.lines();
    let Some(req_line) = lines.next() else {
        return;
    };
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let full_path = parts.next().unwrap_or("/");

    let mut content_len: u64 = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
    }

    if method == "GET" && full_path.starts_with("/dl/") {
        let idx: usize = full_path[4..].parse().unwrap_or(usize::MAX);
        let entry = state
            .lock()
            .ok()
            .and_then(|st| st.shared_files.get(idx).cloned());
        let Some(file_entry) = entry else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nNot Found");
            return;
        };
        let Ok(mut f) = File::open(&file_entry.path) else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nNot Found");
            return;
        };
        let resp_hdr = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"{}\"\r\nConnection: close\r\n\r\n",
            file_entry.size,
            file_entry.name.replace('"', "_")
        );
        if stream.write_all(resp_hdr.as_bytes()).is_err() {
            return;
        }
        let mut sent: u64 = 0;
        let total = file_entry.size.max(1);
        let mut chunk = [0u8; 32_768];
        while let Ok(n) = f.read(&mut chunk) {
            if n == 0 {
                break;
            }
            if stream.write_all(&chunk[..n]).is_err() {
                break;
            }
            sent += n as u64;
            if let Ok(mut st) = state.lock() {
                st.active_transfer = Some(format!("Sending {}", file_entry.name));
                st.progress = (sent as f32 / total as f32).clamp(0.0, 1.0);
            }
        }
        if let Ok(mut st) = state.lock() {
            st.active_transfer = None;
            st.progress = 1.0;
            st.event_seq = st.event_seq.wrapping_add(1);
        }
        return;
    }

    if method == "PUT" && full_path.starts_with("/up") {
        let raw_name = full_path
            .split_once("name=")
            .map(|(_, v)| v)
            .unwrap_or("mobile_upload.bin");
        let clean_name = sanitize_filename(raw_name);
        let dest_dir = receive_drop_dir();
        let dest_path = unique_dest_path(&dest_dir, &clean_name);

        let Ok(mut out_file) = File::create(&dest_path) else {
            let _ = stream.write_all(b"HTTP/1.1 500 Error\r\nContent-Length: 5\r\n\r\nError");
            return;
        };

        let already = &hdr_buf[header_end..];
        let mut recvd: u64 = 0;
        if !already.is_empty() {
            let to_write = (already.len() as u64).min(content_len) as usize;
            let _ = out_file.write_all(&already[..to_write]);
            recvd += to_write as u64;
        }
        if let Ok(mut st) = state.lock() {
            st.active_transfer = Some(format!("Receiving {}", clean_name));
            st.progress = if content_len > 0 {
                (recvd as f32 / content_len as f32).clamp(0.0, 1.0)
            } else {
                0.5
            };
        }

        let mut chunk = [0u8; 32_768];
        while recvd < content_len {
            let Ok(n) = stream.read(&mut chunk) else {
                break;
            };
            if n == 0 {
                break;
            }
            let take = ((content_len - recvd) as usize).min(n);
            if out_file.write_all(&chunk[..take]).is_err() {
                break;
            }
            recvd += take as u64;
            if let Ok(mut st) = state.lock() {
                st.active_transfer = Some(format!("Receiving {}", clean_name));
                st.progress = (recvd as f32 / content_len.max(1) as f32).clamp(0.0, 1.0);
            }
        }
        let _ = out_file.flush();
        if let Ok(mut st) = state.lock() {
            st.active_transfer = None;
            st.progress = 1.0;
            st.last_received = Some(clean_name);
            st.event_seq = st.event_seq.wrapping_add(1);
        }
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK");
        return;
    }

    // Default GET / — Sleek responsive iOS & Android web dropzone
    let files_snapshot = state
        .lock()
        .map(|st| st.shared_files.clone())
        .unwrap_or_default();
    let mut list_html = String::new();
    if files_snapshot.is_empty() {
        list_html.push_str("<p class='muted'>Drag any file onto the Windows Notch to share it instantly here.</p>");
    } else {
        for (idx, f) in files_snapshot.iter().enumerate() {
            list_html.push_str(&format!(
                "<a class='row' href='/dl/{idx}'><span>{name}</span><span class='sz'>{sz} &darr;</span></a>",
                idx = idx,
                name = html_escape(&f.name),
                sz = format_bytes(f.size)
            ));
        }
    }

    let page = format!(
        "<!doctype html><html><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'>\
<title>MacyDrop LAN</title><style>\
body{{font-family:-apple-system,system-ui,sans-serif;background:#0d0e12;color:#f5f5f7;margin:0;padding:22px}}\
.card{{background:#1b1d24;border:1px solid rgba(255,255,255,.12);border-radius:18px;padding:18px;margin-bottom:16px}}\
h2{{margin:0 0 12px;font-size:17px}}.muted{{color:#9aa0b0;font-size:13px;margin:6px 0}}\
.row{{display:flex;justify-content:space-between;align-items:center;background:#262934;color:#fff;text-decoration:none;padding:12px 14px;border-radius:12px;margin-top:8px;font-size:14px}}\
.sz{{color:#0a84ff;font-weight:600}}button,label.btn{{display:block;text-align:center;background:#0a84ff;color:#fff;border:0;border-radius:12px;padding:13px;font-size:15px;font-weight:600;cursor:pointer;margin-top:10px}}\
input[type=file]{{display:none}}#bar{{height:6px;background:#0a84ff;width:0%;border-radius:3px;transition:width .1s}}\
</style></head><body>\
<div class='card'><h2>From Windows Notch</h2>{list_html}</div>\
<div class='card'><h2>Send to Windows PC (iOS &amp; Android)</h2>\
<p class='muted'>Saves directly to Downloads\\MacyDrop on your PC.</p>\
<label class='btn'>Choose Photo / File<input id='f' type='file' multiple onchange='up()'></label>\
<div style='background:#262934;border-radius:3px;margin-top:12px;overflow:hidden'><div id='bar'></div></div>\
<p class='muted' id='st'></p></div>\
<p class='muted'>Note: Apple AirDrop uses proprietary AWDL; MacyDrop bridges iOS &amp; Android universally over local Wi-Fi HTTP.</p>\
<script>async function up(){{const el=document.getElementById('f'),st=document.getElementById('st'),bar=document.getElementById('bar');\
for(const file of el.files){{st.textContent='Sending '+file.name+'...';await new Promise((res)=>{{const x=new XMLHttpRequest();\
x.open('PUT','/up?name='+encodeURIComponent(file.name));x.upload.onprogress=(e)=>{{if(e.lengthComputable)bar.style.width=(e.loaded/e.total*100)+'%'}};\
x.onload=()=>res();x.onerror=()=>res();x.send(file);}});}}st.textContent='Sent to PC Downloads\\MacyDrop!';bar.style.width='100%';}}</script>\
</body></html>"
    );

    let hdr = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        page.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(page.as_bytes());
}

fn unique_dest_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(filename)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let ext = Path::new(filename)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 1..1000 {
        let p = dir.join(format!("{}_{}{}", stem, n, ext));
        if !p.exists() {
            return p;
        }
    }
    candidate
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ============================================================================
// Pure-Rust ISO/IEC 18004 QR Code Generator (Version 3, 29x29, ECC-L, Byte Mode)
// ============================================================================

const QR_N: usize = 29; // Version 3 = 29x29 modules (55 data bytes, 15 ECC bytes)

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D; // x^8 + x^4 + x^3 + x^2 + 1 (0x11D)
        }
        b >>= 1;
    }
    p
}

fn gf_pow2(exp: usize) -> u8 {
    let mut v = 1u8;
    for _ in 0..exp {
        v = gf_mul(v, 2);
    }
    v
}

fn rs_encode_15(data: &[u8; 55]) -> [u8; 15] {
    // Build generator polynomial g(x) = prod_{i=0..14} (x - 2^i)
    let mut gen = [0u8; 16];
    gen[0] = 1;
    for i in 0..15 {
        let root = gf_pow2(i);
        for j in (1..=i + 1).rev() {
            gen[j] = gen[j - 1] ^ gf_mul(gen[j], root);
        }
        gen[0] = gf_mul(gen[0], root);
    }
    // gen[15] is x^15 coeff (1), gen[0] is constant term
    let mut rem = [0u8; 15];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1..15, 0);
        rem[14] = 0;
        for j in 0..15 {
            // gen[14 - j] corresponds to x^(14 - j)
            rem[j] ^= gf_mul(gen[14 - j], factor);
        }
    }
    rem
}

pub fn encode_qr_v3(text: &str) -> [[bool; QR_N]; QR_N] {
    let raw = text.as_bytes();
    let len = raw.len().min(53);

    // 1. Pack Byte-mode codewords (0100 + 8-bit length + bytes + 0000 + pad)
    let mut bits: Vec<bool> = Vec::with_capacity(55 * 8);
    for b in [false, true, false, false] {
        bits.push(b);
    }
    for shift in (0..8).rev() {
        bits.push(((len >> shift) & 1) != 0);
    }
    for &byte in &raw[..len] {
        for shift in (0..8).rev() {
            bits.push(((byte >> shift) & 1) != 0);
        }
    }
    for _ in 0..4 {
        if bits.len() < 55 * 8 {
            bits.push(false);
        }
    }
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data = [0u8; 55];
    let filled_bytes = bits.len() / 8;
    for i in 0..filled_bytes {
        let mut v = 0u8;
        for b in 0..8 {
            v = (v << 1) | (bits[i * 8 + b] as u8);
        }
        data[i] = v;
    }
    let pads = [0xECu8, 0x11u8];
    for i in filled_bytes..55 {
        data[i] = pads[(i - filled_bytes) % 2];
    }

    let ecc = rs_encode_15(&data);
    let mut codewords = [0u8; 70];
    codewords[..55].copy_from_slice(&data);
    codewords[55..].copy_from_slice(&ecc);

    // 2. Reserve function patterns
    let mut mat = [[false; QR_N]; QR_N];
    let mut is_func = [[false; QR_N]; QR_N];

    let mut place_finder = |r0: usize, c0: usize| {
        for dr in 0..7 {
            for dc in 0..7 {
                let dark = dr == 0
                    || dr == 6
                    || dc == 0
                    || dc == 6
                    || ((2..=4).contains(&dr) && (2..=4).contains(&dc));
                mat[r0 + dr][c0 + dc] = dark;
                is_func[r0 + dr][c0 + dc] = true;
            }
        }
    };
    place_finder(0, 0);
    place_finder(0, QR_N - 7);
    place_finder(QR_N - 7, 0);

    // White separators around finders
    for i in 0..8 {
        for &(r, c) in &[
            (7, i),
            (i, 7),
            (7, QR_N - 8 + i),
            (i, QR_N - 8),
            (QR_N - 8, i),
            (QR_N - 8 + i, 7),
        ] {
            if r < QR_N && c < QR_N {
                mat[r][c] = false;
                is_func[r][c] = true;
            }
        }
    }

    // Alignment pattern at (22, 22) -> top-left (20, 20)
    for dr in 0..5 {
        for dc in 0..5 {
            let dark = dr == 0 || dr == 4 || dc == 0 || dc == 4 || (dr == 2 && dc == 2);
            mat[20 + dr][20 + dc] = dark;
            is_func[20 + dr][20 + dc] = true;
        }
    }

    // Timing patterns
    for i in 8..QR_N - 8 {
        let dark = i % 2 == 0;
        mat[6][i] = dark;
        is_func[6][i] = true;
        mat[i][6] = dark;
        is_func[i][6] = true;
    }

    // Dark module & reserve format info strips
    mat[QR_N - 8][8] = true;
    is_func[QR_N - 8][8] = true;
    for i in 0..9 {
        if i != 6 {
            is_func[8][i] = true;
            is_func[i][8] = true;
        }
    }
    for i in 0..8 {
        is_func[8][QR_N - 1 - i] = true;
        if i < 7 {
            is_func[QR_N - 1 - i][8] = true;
        }
    }

    // 3. Zig-zag data module placement + Mask 0 ((r + c) % 2 == 0)
    let mut bit_idx = 0usize;
    let total_bits = 70 * 8;
    let mut col = (QR_N - 1) as i32;
    let mut upward = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..QR_N {
            let row = if upward { QR_N - 1 - step } else { step };
            for dx in 0..2 {
                let c = (col - dx) as usize;
                if !is_func[row][c] {
                    let mut dark = if bit_idx < total_bits {
                        let cw = codewords[bit_idx / 8];
                        let sh = 7 - (bit_idx % 8);
                        bit_idx += 1;
                        ((cw >> sh) & 1) != 0
                    } else {
                        false
                    };
                    if (row + c) % 2 == 0 {
                        dark = !dark;
                    }
                    mat[row][c] = dark;
                }
            }
        }
        upward = !upward;
        col -= 2;
    }

    // 4. Exact BCH (15, 5) Format Info for ECC-L (01) + Mask 0 (000) -> data5 = 0b01000
    let data5: u32 = 0b01_000;
    let mut rem = data5 << 10;
    for i in (10..15).rev() {
        if (rem & (1 << i)) != 0 {
            rem ^= 0x537 << (i - 10);
        }
    }
    let fmt = ((data5 << 10) | rem) ^ 0x5412;

    let tl_coords: [(usize, usize); 15] = [
        (0, 8),
        (1, 8),
        (2, 8),
        (3, 8),
        (4, 8),
        (5, 8),
        (7, 8),
        (8, 8),
        (8, 7),
        (8, 5),
        (8, 4),
        (8, 3),
        (8, 2),
        (8, 1),
        (8, 0),
    ];
    for (bit_pos, &(r, c)) in tl_coords.iter().enumerate() {
        mat[r][c] = ((fmt >> bit_pos) & 1) != 0;
    }
    for bit_pos in 0..8 {
        mat[8][QR_N - 1 - bit_pos] = ((fmt >> bit_pos) & 1) != 0;
    }
    for bit_pos in 8..15 {
        mat[QR_N - 15 + bit_pos][8] = ((fmt >> bit_pos) & 1) != 0;
    }

    mat
}

pub fn render_qr_canvas(url: &str, size_px: i32) -> Canvas {
    let mat = encode_qr_v3(url);
    let mut c = Canvas::new(size_px, size_px);
    c.clear(Rgba::new(0, 0, 0, 0));
    c.fill_rounded_rect(0.0, 0.0, size_px as f32, size_px as f32, 10.0, Rgba::rgb(255, 255, 255));

    let quiet = 6;
    let usable = (size_px - quiet * 2).max(QR_N as i32);
    let mod_px = (usable as f32) / (QR_N as f32);
    let ox = (size_px as f32 - mod_px * QR_N as f32) * 0.5;

    for r in 0..QR_N {
        for col in 0..QR_N {
            if mat[r][col] {
                let x0 = (ox + col as f32 * mod_px).floor() as i32;
                let y0 = (ox + r as f32 * mod_px).floor() as i32;
                let x1 = (ox + (col + 1) as f32 * mod_px).ceil() as i32;
                let y1 = (ox + (r + 1) as f32 * mod_px).ceil() as i32;
                c.fill_rect(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1), Rgba::rgb(14, 16, 22));
            }
        }
    }
    c
}

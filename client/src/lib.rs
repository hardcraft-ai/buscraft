//! Talk to a BusCraft adapter over USB serial, TCP (Wi-Fi) or Bluetooth LE. All three carry the same line protocol:
//! lines starting with `++` configure the adapter, other lines go to the instrument.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use btleplug::api::{Central, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Manager, Peripheral};
use futures::StreamExt;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use uuid::Uuid;

pub const TCP_PORT: u16 = 5025;
pub const SERVICE: Uuid = Uuid::from_u128(0xB72B0001_CE61_48A9_8A39_81A476335192);
pub const CHAR_COMMAND: Uuid = Uuid::from_u128(0xB72B0002_CE61_48A9_8A39_81A476335192);
pub const CHAR_RESPONSE: Uuid = Uuid::from_u128(0xB72B0003_CE61_48A9_8A39_81A476335192);
const USB_VID: u16 = 0x2e8a;

/// A way to reach an adapter.
#[derive(Clone, Debug)]
pub enum Target {
    /// Serial port path, e.g. /dev/cu.usbmodem1101 or COM5
    Usb(String),
    /// Host name or address, optionally with :port (default 5025)
    Tcp(String),
    /// BLE peripheral id from [`scan_ble`]; empty = first adapter found
    Ble(String),
}

/// An adapter found by [`list_usb`] or [`scan_ble`].
#[derive(Clone, Debug)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub detail: String,
}

/// Serial ports that look like BusCraft adapters (Raspberry Pi vendor id, "BusCraft" product name).
pub fn list_usb() -> Result<Vec<Found>> {
    let mut out = Vec::new();
    for p in serialport::available_ports()? {
        // macOS lists every port twice; the call-out device (cu.*) is the one to open
        if p.port_name.starts_with("/dev/tty.") {
            continue;
        }
        if let serialport::SerialPortType::UsbPort(u) = &p.port_type {
            let product = u.product.clone().unwrap_or_default();
            if u.vid == USB_VID && product.contains("BusCraft") {
                out.push(Found {
                    id: p.port_name.clone(),
                    name: product,
                    detail: u.serial_number.clone().unwrap_or_default(),
                });
            }
        }
    }
    Ok(out)
}

async fn ble_central() -> Result<btleplug::platform::Adapter> {
    let manager = Manager::new().await?;
    manager.adapters().await?.into_iter().next().ok_or_else(|| anyhow!("no Bluetooth adapter"))
}

async fn ble_find(scan: Duration) -> Result<Vec<(Peripheral, Found)>> {
    let central = ble_central().await?;
    central.start_scan(ScanFilter { services: vec![SERVICE] }).await?;
    tokio::time::sleep(scan).await;
    central.stop_scan().await.ok();
    let mut out = Vec::new();
    for p in central.peripherals().await? {
        let Some(props) = p.properties().await? else { continue };
        let name = props.local_name.unwrap_or_default();
        if !props.services.contains(&SERVICE) && !name.starts_with("BusCraft") {
            continue;
        }
        let rssi = props.rssi.map(|r| format!("{r} dBm")).unwrap_or_default();
        out.push((p.clone(), Found { id: p.id().to_string(), name, detail: rssi }));
    }
    Ok(out)
}

/// Bluetooth LE adapters advertising the BusCraft service.
pub async fn scan_ble(scan: Duration) -> Result<Vec<Found>> {
    Ok(ble_find(scan).await?.into_iter().map(|(_, f)| f).collect())
}

enum Writer {
    Serial(Arc<Mutex<Box<dyn serialport::SerialPort>>>),
    Tcp(tokio::net::tcp::OwnedWriteHalf),
    Ble(Peripheral, btleplug::api::Characteristic),
}

/// An open connection. Replies arrive as raw bytes; [`Connection::query`] collects them.
pub struct Connection {
    writer: Writer,
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    pub description: String,
}

impl Connection {
    pub async fn open(target: &Target) -> Result<Connection> {
        let (tx, rx) = mpsc::unbounded_channel();
        match target {
            Target::Usb(path) => {
                let port = serialport::new(path, 115_200)
                    .timeout(Duration::from_millis(50))
                    .open()
                    .with_context(|| format!("cannot open {path}"))?;
                let mut reader = port.try_clone()?;
                std::thread::spawn(move || {
                    let mut buf = [0u8; 512];
                    loop {
                        match reader.read(&mut buf) {
                            Ok(0) => {}
                            Ok(n) => {
                                if tx.send(buf[..n].to_vec()).is_err() {
                                    break;
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                                if tx.is_closed() {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                });
                Ok(Connection {
                    writer: Writer::Serial(Arc::new(Mutex::new(port))),
                    rx,
                    description: format!("USB {path}"),
                })
            }
            Target::Tcp(host) => {
                let addr = if host.contains(':') { host.clone() } else { format!("{host}:{TCP_PORT}") };
                // The adapter has no IPv6, while mDNS names often resolve to a link-local IPv6 address first.
                let mut addrs: Vec<std::net::SocketAddr> =
                    tokio::net::lookup_host(&addr).await.with_context(|| format!("cannot resolve {addr}"))?.collect();
                addrs.sort_by_key(|a| a.is_ipv6());
                let mut stream = None;
                for a in &addrs {
                    if let Ok(Ok(s)) = tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(a)).await {
                        stream = Some(s);
                        break;
                    }
                }
                let stream = stream.ok_or_else(|| anyhow!("{addr}: no answer"))?;
                stream.set_nodelay(true)?;
                let (mut read, write) = stream.into_split();
                tokio::spawn(async move {
                    use tokio::io::AsyncReadExt;
                    let mut buf = [0u8; 1024];
                    while let Ok(n) = read.read(&mut buf).await {
                        if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                });
                Ok(Connection { writer: Writer::Tcp(write), rx, description: format!("network {addr}") })
            }
            Target::Ble(id) => {
                let found = ble_find(Duration::from_secs(3)).await?;
                let (p, f) = found
                    .into_iter()
                    .find(|(_, f)| id.is_empty() || &f.id == id)
                    .ok_or_else(|| anyhow!("BusCraft not found over Bluetooth"))?;
                p.connect().await?;
                p.discover_services().await?;
                let chars = p.characteristics();
                let cmd = chars.iter().find(|c| c.uuid == CHAR_COMMAND).cloned().ok_or_else(|| anyhow!("no Command characteristic"))?;
                let resp = chars.iter().find(|c| c.uuid == CHAR_RESPONSE).cloned().ok_or_else(|| anyhow!("no Response characteristic"))?;
                p.subscribe(&resp).await?;
                let mut notes = p.notifications().await?;
                tokio::spawn(async move {
                    while let Some(n) = notes.next().await {
                        if n.uuid == CHAR_RESPONSE && tx.send(n.value).is_err() {
                            break;
                        }
                    }
                });
                Ok(Connection { writer: Writer::Ble(p, cmd), rx, description: format!("Bluetooth {}", f.name) })
            }
        }
    }

    /// Sends one line. Over Bluetooth every write ends a line, so the newline is left out there.
    pub async fn send_line(&mut self, line: &str) -> Result<()> {
        match &mut self.writer {
            Writer::Serial(port) => {
                let mut p = port.lock().map_err(|_| anyhow!("serial port lock"))?;
                p.write_all(format!("{line}\n").as_bytes())?;
                p.flush()?;
            }
            Writer::Tcp(w) => w.write_all(format!("{line}\n").as_bytes()).await?,
            Writer::Ble(p, c) => p.write(c, line.as_bytes(), WriteType::WithResponse).await?,
        }
        Ok(())
    }

    /// Sends a line and returns the reply line, without its line end. For commands that answer with exactly one line,
    /// such as `++id` and the `++fw` family; much faster than [`Connection::query`], which waits for silence.
    pub async fn ask(&mut self, line: &str, max: Duration) -> Result<String> {
        while self.rx.try_recv().is_ok() {}
        self.send_line(line).await?;
        read_line(&mut self.rx, max).await
    }

    /// Sends a line and returns what comes back until the link has been quiet for `quiet` (at most `max`).
    pub async fn query(&mut self, line: &str, quiet: Duration, max: Duration) -> Result<String> {
        while self.rx.try_recv().is_ok() {}
        self.send_line(line).await?;
        read_reply(&mut self.rx, quiet, max).await
    }

    pub async fn close(self) {
        if let Writer::Ble(p, _) = &self.writer {
            p.disconnect().await.ok();
        }
    }
}

/// Collects reply bytes up to the first line end (at most `max`). Shared with transports outside this crate.
pub async fn read_line(rx: &mut mpsc::UnboundedReceiver<Vec<u8>>, max: Duration) -> Result<String> {
    let mut out = Vec::new();
    let end = tokio::time::Instant::now() + max;
    while !out.contains(&b'\n') {
        let left = end.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Some(chunk)) => out.extend(chunk),
            Ok(None) => bail!("connection closed"),
            Err(_) => bail!("no reply"),
        }
    }
    Ok(String::from_utf8_lossy(&out).lines().next().unwrap_or("").trim_end().to_string())
}

/// Collects reply bytes until the link has been quiet for `quiet` (at most `max`). Shared with transports that live
/// outside this crate, such as the Android ones in the app.
pub async fn read_reply(rx: &mut mpsc::UnboundedReceiver<Vec<u8>>, quiet: Duration, max: Duration) -> Result<String> {
    let mut out = Vec::new();
    let end = tokio::time::Instant::now() + max;
    loop {
        let left = end.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(quiet.min(left), rx.recv()).await {
            Ok(Some(chunk)) => out.extend(chunk),
            Ok(None) => bail!("connection closed"),
            Err(_) => break,
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

// ---- Firmware update (fw-pico 0.3.0 and later: bootloader with a staging slot, trial start and confirmation) ----

/// A firmware update file (`.fw`, made by `fw-pico/tools/fwimage.py`).
pub struct Firmware {
    pub version: String,
    /// Board the image was built for, e.g. `pico_w`. The adapter refuses an image for another board.
    pub target: String,
    pub sha256: [u8; 32],
    pub image: Vec<u8>,
}

impl Firmware {
    pub fn parse(data: &[u8]) -> Result<Firmware> {
        let word = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        if data.len() < 96 || &data[..4] != b"BCFW" || crc32(&data[..84]) != word(84) {
            bail!("not a BusCraft update file (.fw)");
        }
        let (header, size) = (word(4) as usize, word(8) as usize);
        if header < 88 || data.len() != header + size {
            bail!("the update file is cut short");
        }
        let text = |b: &[u8]| String::from_utf8_lossy(b).trim_end_matches('\0').to_string();
        Ok(Firmware {
            version: text(&data[44..68]),
            target: text(&data[68..84]),
            sha256: data[12..44].try_into().unwrap(),
            image: data[header..].to_vec(),
        })
    }
}

/// CRC-32 as in zlib.
fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for b in data {
        c ^= *b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg());
        }
    }
    !c
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(ABC[(n >> 18) as usize & 63] as char);
        out.push(ABC[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { ABC[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { ABC[n as usize & 63] as char } else { '=' });
    }
    out
}

/// A link that answers one line with one line. Implemented by [`Connection`] and by the app's Android transports.
pub trait Link: Send {
    fn ask(&mut self, line: &str, max: Duration) -> impl std::future::Future<Output = Result<String>> + Send;
    /// Image bytes that fit in one `++fw data` line on this link.
    fn chunk(&self) -> usize {
        288
    }
}

impl Link for Connection {
    async fn ask(&mut self, line: &str, max: Duration) -> Result<String> {
        Connection::ask(self, line, max).await
    }
    fn chunk(&self) -> usize {
        // A Bluetooth write carries one line and has to fit in one packet: 120 bytes are 160 characters of base64
        if matches!(self.writer, Writer::Ble(..)) { 120 } else { 288 }
    }
}

fn adapter_error(reply: &str) -> anyhow::Error {
    let text = reply.strip_prefix("error: ").unwrap_or(reply);
    anyhow!("{}", text.strip_prefix("fw ").unwrap_or(text))
}

/// Sends the image to the adapter's staging slot and has it checked there. Nothing changes on the adapter yet.
/// A lost reply is answered by sending the line again; the adapter says which offset it expects.
pub async fn firmware_send<L: Link>(link: &mut L, fw: &Firmware, progress: &mut (dyn FnMut(usize, usize) + Send)) -> Result<()> {
    let sha: String = fw.sha256.iter().map(|b| format!("{b:02x}")).collect();
    let reply = link.ask(&format!("++fw begin {} {} {} {}", fw.image.len(), sha, fw.target, fw.version), Duration::from_secs(5)).await?;
    if !reply.starts_with("ok") {
        return Err(adapter_error(&reply));
    }
    let (size, chunk) = (fw.image.len(), link.chunk());
    let (mut sent, mut lost) = (0usize, 0);
    while sent < size {
        let line = format!("++fw data {} {}", sent, base64(&fw.image[sent..(sent + chunk).min(size)]));
        let reply = match link.ask(&line, Duration::from_secs(5)).await {
            Ok(r) => r,
            Err(e) => {
                lost += 1;
                if lost > 5 {
                    return Err(e);
                }
                continue;
            }
        };
        let at = reply.strip_prefix("ok ").or_else(|| reply.strip_prefix("error: fw expected ")).and_then(|n| n.parse::<usize>().ok());
        match at {
            Some(n) => sent = n,
            None => return Err(adapter_error(&reply)),
        }
        progress(sent, size);
    }
    let reply = link.ask("++fw end", Duration::from_secs(20)).await?;
    if reply != "ok staged" {
        return Err(adapter_error(&reply));
    }
    Ok(())
}

/// Tells the adapter to restart and exchange the staged image with the running one. The link goes down: connect
/// again (the exchange takes about 20 s) and call [`firmware_confirm`].
pub async fn firmware_install<L: Link>(link: &mut L) -> Result<()> {
    match link.ask("++fw install", Duration::from_secs(3)).await {
        Ok(reply) if !reply.starts_with("ok") => Err(adapter_error(&reply)),
        _ => Ok(()),    // a lost reply means the adapter is already restarting; firmware_confirm checks what runs
    }
}

/// After reconnecting: checks that the new version runs and confirms it. Without the confirmation the adapter
/// returns to the previous image at its next restart, at the latest after five minutes. Returns the state of both
/// slots, e.g. `A ok 0.3.1, B ok 0.3.0`.
pub async fn firmware_confirm<L: Link>(link: &mut L, version: &str) -> Result<String> {
    let state = link.ask("++fw", Duration::from_secs(5)).await?;
    if !state.starts_with(&format!("fw-pico {version} ")) {
        bail!("the new image is not running: {state}");
    }
    let reply = link.ask("++fw confirm", Duration::from_secs(5)).await?;
    if !reply.starts_with("ok") {
        return Err(adapter_error(&reply));
    }
    link.ask("++fw verify", Duration::from_secs(20)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_zlib() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn firmware_file_is_checked() {
        let image = vec![7u8; 1000];
        let mut f = b"BCFW".to_vec();
        f.extend(96u32.to_le_bytes());
        f.extend(1000u32.to_le_bytes());
        f.extend([0u8; 32]);
        f.extend(format!("{:\0<24}", "0.3.1").bytes());
        f.extend(format!("{:\0<16}", "pico_w").bytes());
        f.extend(crc32(&f).to_le_bytes());
        f.resize(96, 0);
        f.extend(&image);
        let fw = Firmware::parse(&f).unwrap();
        assert_eq!((fw.version.as_str(), fw.target.as_str(), fw.image.len()), ("0.3.1", "pico_w", 1000));
        f[20] ^= 1;
        assert!(Firmware::parse(&f).is_err());
        assert!(Firmware::parse(&f[..500]).is_err());
    }
}

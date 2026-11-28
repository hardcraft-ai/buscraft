// BusCraft command line client.
//   buscraft list                         adapters on USB and Bluetooth
//   buscraft usb [PORT] LINE...           send lines over USB serial (first adapter if PORT is left out)
//   buscraft net HOST LINE...             over the network, port 5025 (HOST: buscraft-xxxxxx.local or an address)
//   buscraft ble LINE...                  over Bluetooth LE (first adapter found)
//   buscraft update usb [PORT] FILE.fw    update the adapter's firmware (USB or Bluetooth; not over the network)
//   buscraft update ble FILE.fw

use std::time::Duration;

use anyhow::{bail, Result};
use buscraft::{firmware_confirm, firmware_install, firmware_send, list_usb, scan_ble, Connection, Firmware, Target};

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        println!("usage: buscraft list | usb [PORT] LINE... | net HOST LINE... | ble LINE... | update usb|ble [PORT] FILE.fw  (buscraft {})",
                 env!("CARGO_PKG_VERSION"));
        return Ok(());
    };
    if cmd == "--version" || cmd == "-V" {
        println!("buscraft {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let rest = &args[1..];
    if cmd == "update" {
        return update(rest).await;
    }
    // A first argument that is not a protocol line names the port or host.
    let named = rest.first().filter(|a| !a.starts_with("++") && !a.contains('?') && !a.contains(' ')).cloned();
    let lines = if named.is_some() { &rest[1..] } else { rest };
    let target = match cmd.as_str() {
        "list" => {
            for f in list_usb()? {
                println!("usb  {}  {} {}", f.id, f.name, f.detail);
            }
            for f in scan_ble(Duration::from_secs(3)).await? {
                println!("ble  {}  {} {}", f.id, f.name, f.detail);
            }
            return Ok(());
        }
        "usb" => Target::Usb(match named {
            Some(p) => p,
            None => match list_usb()?.into_iter().next() {
                Some(f) => f.id,
                None => bail!("no BusCraft adapter on USB"),
            },
        }),
        "net" => match named {
            Some(host) => Target::Tcp(host),
            None => bail!("give the adapter's name (buscraft-xxxxxx.local, printed by ++id) or address"),
        },
        "ble" => Target::Ble(String::new()),
        other => bail!("unknown command {other}"),
    };
    let mut c = Connection::open(&target).await?;
    eprintln!("connected: {}", c.description);
    for line in lines {
        let reply = c.query(line, Duration::from_millis(300), Duration::from_secs(5)).await?;
        println!("> {line}");
        print!("{reply}");
    }
    c.close().await;
    Ok(())
}

/// The adapter found again after its restart: the same port or the same serial number on USB, the same id on Bluetooth.
async fn reopen(target: &Target, serial: &str) -> Result<Connection> {
    let end = tokio::time::Instant::now() + Duration::from_secs(120);
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let again = match target {
            Target::Usb(path) => {
                let found = list_usb().unwrap_or_default().into_iter().find(|f| if serial.is_empty() { &f.id == path } else { f.detail == serial });
                match found {
                    Some(f) => Target::Usb(f.id),
                    None if tokio::time::Instant::now() < end => continue,
                    None => bail!("the adapter did not come back on USB"),
                }
            }
            other => other.clone(),
        };
        if let Ok(mut c) = Connection::open(&again).await {
            if c.ask("++id", Duration::from_secs(2)).await.is_ok() {
                return Ok(c);
            }
            c.close().await;
        }
        if tokio::time::Instant::now() >= end {
            bail!("the adapter did not come back");
        }
    }
}

async fn update(args: &[String]) -> Result<()> {
    let (Some(link), Some(file)) = (args.first(), args.last().filter(|_| args.len() >= 2)) else {
        bail!("usage: buscraft update usb [PORT] FILE.fw | buscraft update ble FILE.fw");
    };
    let fw = Firmware::parse(&std::fs::read(file).map_err(|e| anyhow::anyhow!("{file}: {e}"))?)?;
    let (target, serial) = match link.as_str() {
        "usb" => {
            let all = list_usb()?;
            let found = if args.len() > 2 { all.into_iter().find(|f| f.id == args[1]) } else { all.into_iter().next() };
            match found {
                Some(f) => (Target::Usb(f.id), f.detail),
                None if args.len() > 2 => (Target::Usb(args[1].clone()), String::new()),
                None => bail!("no BusCraft adapter on USB"),
            }
        }
        "ble" => match scan_ble(Duration::from_secs(3)).await?.into_iter().next() {
            Some(f) => (Target::Ble(f.id), String::new()),
            None => bail!("BusCraft not found over Bluetooth"),
        },
        _ => bail!("firmware goes over usb or ble; the adapter does not accept it over the network"),
    };
    let mut c = Connection::open(&target).await?;
    println!("adapter: {}", c.ask("++id", Duration::from_secs(3)).await?);
    println!("before:  {}", c.ask("++fw", Duration::from_secs(3)).await?);
    let started = std::time::Instant::now();
    let mut shown = 0;
    firmware_send(&mut c, &fw, &mut |sent, size| {
        let percent = sent * 100 / size;
        if percent >= shown + 10 {
            shown = percent - percent % 10;
            eprintln!("{shown} %");
        }
    })
    .await?;
    println!("sent {} bytes in {:.1} s", fw.image.len(), started.elapsed().as_secs_f64());
    firmware_install(&mut c).await?;
    c.close().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let mut c = reopen(&target, &serial).await?;
    println!("back after {:.1} s: {}", started.elapsed().as_secs_f64(), c.ask("++id", Duration::from_secs(3)).await?);
    let slots = firmware_confirm(&mut c, &fw.version).await?;
    println!("after:   {}", c.ask("++fw", Duration::from_secs(3)).await?);
    println!("slots:   {slots}");
    c.close().await;
    Ok(())
}
